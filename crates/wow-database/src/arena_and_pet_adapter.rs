// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapters for WotLK 3.4.3 Arena Teams (`ArenaTeam.cpp`) and Hunter
//! Pet Stables (`Pet.cpp`, Wave P2.36 / L16 & L19 / #48).

use std::sync::Arc;

use sqlx::Row;
use wow_persistence::{
    ArenaPetPersistenceOutcomeLikeCpp, ArenaTeamMemberPersistRowLikeCpp,
    ArenaTeamPersistRowLikeCpp, ArenaTeamPersistencePortLikeCpp,
    BattlegroundDataPersistencePortLikeCpp, CharacterBgDataPersistRowLikeCpp,
    CharacterGlyphPersistRowLikeCpp, CharacterPetPersistRowLikeCpp,
    GlyphAndPetTalentPersistencePortLikeCpp, LoadedArenaSnapshotLikeCpp, PersistenceFutureLikeCpp,
    PetAuraPersistRowLikeCpp, PetSpellPersistRowLikeCpp, PetStablePersistencePortLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOAD_ARENA_TEAMS_SQL: &str = "SELECT CAST(arenaTeamId AS UNSIGNED), name, CAST(captainGuid AS UNSIGNED), \
     CAST(type AS UNSIGNED), CAST(rating AS UNSIGNED), CAST(seasonGames AS UNSIGNED), \
     CAST(seasonWins AS UNSIGNED), CAST(weekGames AS UNSIGNED), CAST(weekWins AS UNSIGNED), \
     CAST(`rank` AS UNSIGNED), CAST(backgroundColor AS UNSIGNED), CAST(emblemStyle AS UNSIGNED), \
     CAST(emblemColor AS UNSIGNED), CAST(borderStyle AS UNSIGNED), CAST(borderColor AS UNSIGNED) \
     FROM arena_team ORDER BY arenaTeamId ASC";

const LOAD_ARENA_TEAM_MEMBERS_SQL: &str = "SELECT CAST(atm.arenaTeamId AS UNSIGNED), CAST(atm.guid AS UNSIGNED), \
     CAST(atm.personalRating AS UNSIGNED), CAST(atm.weekGames AS UNSIGNED), \
     CAST(atm.weekWins AS UNSIGNED), CAST(atm.seasonGames AS UNSIGNED), \
     CAST(atm.seasonWins AS UNSIGNED), \
     CAST(COALESCE(cas.matchMakerRating, 1500) AS UNSIGNED), \
     CAST(COALESCE(cas.slot, 0) AS UNSIGNED) \
     FROM arena_team_member atm \
     LEFT JOIN arena_team at ON at.arenaTeamId = atm.arenaTeamId \
     LEFT JOIN character_arena_stats cas ON cas.guid = atm.guid \
       AND cas.slot = (CASE at.type WHEN 2 THEN 0 WHEN 3 THEN 1 ELSE 2 END) \
     ORDER BY atm.arenaTeamId ASC, atm.guid ASC";

const LOAD_OWNER_PETS_SQL: &str = "SELECT CAST(id AS UNSIGNED), CAST(entry AS UNSIGNED), CAST(modelid AS UNSIGNED), \
     CAST(level AS UNSIGNED), CAST(exp AS UNSIGNED), CAST(Reactstate AS UNSIGNED), \
     CAST(slot AS UNSIGNED), name, CAST(renamed AS UNSIGNED), CAST(curhealth AS UNSIGNED), \
     CAST(curmana AS UNSIGNED), COALESCE(abdata, ''), CAST(savetime AS UNSIGNED), \
     CAST(CreatedBySpell AS UNSIGNED), CAST(PetType AS UNSIGNED), CAST(specialization AS UNSIGNED) \
     FROM character_pet WHERE owner = ? ORDER BY slot ASC, id ASC";

const LOAD_PET_SPELLS_SQL: &str = "SELECT CAST(spell AS UNSIGNED), CAST(active AS UNSIGNED) \
     FROM pet_spell WHERE guid = ? ORDER BY spell ASC";

const LOAD_PET_AURAS_SQL: &str = "SELECT casterGuid, CAST(spell AS UNSIGNED), CAST(effectMask AS UNSIGNED), \
     CAST(recalculateMask AS UNSIGNED), CAST(difficulty AS UNSIGNED), CAST(stackCount AS UNSIGNED), \
     CAST(maxDuration AS SIGNED), CAST(remainTime AS SIGNED), CAST(remainCharges AS UNSIGNED) \
     FROM pet_aura WHERE guid = ?";

const LOAD_PLAYER_BGDATA_SQL: &str = "SELECT CAST(instanceId AS UNSIGNED), CAST(team AS UNSIGNED), \
     CAST(joinX AS DOUBLE), CAST(joinY AS DOUBLE), CAST(joinZ AS DOUBLE), CAST(joinO AS DOUBLE), \
     CAST(joinMapId AS UNSIGNED), CAST(taxiStart AS UNSIGNED), CAST(taxiEnd AS UNSIGNED), \
     CAST(mountSpell AS UNSIGNED), CAST(COALESCE(queueId, 0) AS UNSIGNED) \
     FROM character_battleground_data WHERE guid = ?";

const LOAD_CHARACTER_GLYPHS_SQL: &str = "SELECT CAST(talentGroup AS UNSIGNED), CAST(glyphSlot AS UNSIGNED), CAST(glyphId AS UNSIGNED) \
     FROM character_glyphs WHERE guid = ? ORDER BY talentGroup ASC, glyphSlot ASC";

fn stmt(kind: CharStatements, bind: impl FnOnce(&mut PreparedStatement)) -> PreparedStatement {
    let mut s = PreparedStatement::for_statement(kind);
    bind(&mut s);
    s
}

fn get_u64(row: &sqlx::mysql::MySqlRow, idx: usize) -> u64 {
    row.try_get::<u64, _>(idx)
        .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v.max(0) as u64))
        .unwrap_or(0)
}

fn get_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> String {
    row.try_get::<String, _>(idx)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(idx)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        })
        .unwrap_or_default()
}

async fn commit_statements(
    char_db: &CharacterDatabase,
    statements: Vec<PreparedStatement>,
) -> ArenaPetPersistenceOutcomeLikeCpp {
    let mut trans = SqlTransaction::new();
    for s in statements {
        trans.append(s);
    }
    match trans.commit_with_outcome_like_cpp(char_db.pool()).await {
        Ok(()) => ArenaPetPersistenceOutcomeLikeCpp::Committed,
        Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
            ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: err.to_string(),
            }
        }
        Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
            ArenaPetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                reason: err.to_string(),
            }
        }
    }
}

/// MariaDB implementation of [`ArenaTeamPersistencePortLikeCpp`].
pub struct MariaDbArenaTeamPersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbArenaTeamPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl ArenaTeamPersistencePortLikeCpp for MariaDbArenaTeamPersistenceAdapterLikeCpp {
    fn load_all_arena_teams_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedArenaSnapshotLikeCpp, String>> {
        Box::pin(async move {
            let pool = self.char_db.pool();
            let team_rows = sqlx::query(LOAD_ARENA_TEAMS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_ARENA_TEAMS_SQL: {e}"))?;
            let teams = team_rows
                .iter()
                .map(|r| ArenaTeamPersistRowLikeCpp {
                    arena_team_id: get_u64(r, 0) as u32,
                    name: get_string(r, 1),
                    captain_guid_low: get_u64(r, 2),
                    bracket_type: get_u64(r, 3) as u8,
                    rating: get_u64(r, 4) as u16,
                    season_games: get_u64(r, 5) as u16,
                    season_wins: get_u64(r, 6) as u16,
                    week_games: get_u64(r, 7) as u16,
                    week_wins: get_u64(r, 8) as u16,
                    rank: get_u64(r, 9) as u32,
                    background_color: get_u64(r, 10) as u32,
                    emblem_style: get_u64(r, 11) as u8,
                    emblem_color: get_u64(r, 12) as u32,
                    border_style: get_u64(r, 13) as u8,
                    border_color: get_u64(r, 14) as u32,
                })
                .collect();

            let member_rows = sqlx::query(LOAD_ARENA_TEAM_MEMBERS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("LOAD_ARENA_TEAM_MEMBERS_SQL: {e}"))?;
            let members = member_rows
                .iter()
                .map(|r| ArenaTeamMemberPersistRowLikeCpp {
                    arena_team_id: get_u64(r, 0) as u32,
                    player_guid_low: get_u64(r, 1),
                    personal_rating: get_u64(r, 2) as u16,
                    week_games: get_u64(r, 3) as u16,
                    week_wins: get_u64(r, 4) as u16,
                    season_games: get_u64(r, 5) as u16,
                    season_wins: get_u64(r, 6) as u16,
                    match_maker_rating: get_u64(r, 7) as u16,
                    bracket_slot: get_u64(r, 8) as u8,
                })
                .collect();

            Ok(LoadedArenaSnapshotLikeCpp { teams, members })
        })
    }

    fn create_arena_team_like_cpp(
        &self,
        team: ArenaTeamPersistRowLikeCpp,
        captain_personal_rating: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::INS_ARENA_TEAM, |s| {
                    s.set_u32(0, team.arena_team_id);
                    s.set_string(1, &team.name);
                    s.set_u64(2, team.captain_guid_low);
                    s.set_u8(3, team.bracket_type);
                    s.set_u16(4, team.rating);
                    s.set_u32(5, team.background_color);
                    s.set_u8(6, team.emblem_style);
                    s.set_u32(7, team.emblem_color);
                    s.set_u8(8, team.border_style);
                    s.set_u32(9, team.border_color);
                }),
                stmt(CharStatements::INS_ARENA_TEAM_MEMBER, |s| {
                    s.set_u32(0, team.arena_team_id);
                    s.set_u64(1, team.captain_guid_low);
                    s.set_u16(2, captain_personal_rating);
                }),
            ];
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn delete_arena_team_like_cpp(
        &self,
        arena_team_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::DEL_ARENA_TEAM_MEMBERS, |s| {
                    s.set_u32(0, arena_team_id);
                }),
                stmt(CharStatements::DEL_ARENA_TEAM, |s| {
                    s.set_u32(0, arena_team_id);
                }),
            ];
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn add_arena_member_like_cpp(
        &self,
        arena_team_id: u32,
        player_guid_low: u64,
        personal_rating: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            commit_statements(
                &self.char_db,
                vec![stmt(CharStatements::INS_ARENA_TEAM_MEMBER, |s| {
                    s.set_u32(0, arena_team_id);
                    s.set_u64(1, player_guid_low);
                    s.set_u16(2, personal_rating);
                })],
            )
            .await
        })
    }

    fn remove_arena_member_like_cpp(
        &self,
        arena_team_id: u32,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            commit_statements(
                &self.char_db,
                vec![stmt(CharStatements::DEL_ARENA_TEAM_MEMBER, |s| {
                    s.set_u32(0, arena_team_id);
                    s.set_u64(1, player_guid_low);
                })],
            )
            .await
        })
    }

    fn update_arena_captain_like_cpp(
        &self,
        arena_team_id: u32,
        new_captain_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            commit_statements(
                &self.char_db,
                vec![stmt(CharStatements::UPD_ARENA_TEAM_CAPTAIN, |s| {
                    s.set_u64(0, new_captain_guid_low);
                    s.set_u32(1, arena_team_id);
                })],
            )
            .await
        })
    }

    fn update_arena_team_name_like_cpp(
        &self,
        arena_team_id: u32,
        name: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            commit_statements(
                &self.char_db,
                vec![stmt(CharStatements::UPD_ARENA_TEAM_NAME, |s| {
                    s.set_string(0, &name);
                    s.set_u32(1, arena_team_id);
                })],
            )
            .await
        })
    }

    fn save_arena_match_stats_like_cpp(
        &self,
        team: ArenaTeamPersistRowLikeCpp,
        members: Vec<ArenaTeamMemberPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(1 + members.len() * 2);
            stmts.push(stmt(CharStatements::UPD_ARENA_TEAM_STATS, |s| {
                s.set_u16(0, team.rating);
                s.set_u16(1, team.week_games);
                s.set_u16(2, team.week_wins);
                s.set_u16(3, team.season_games);
                s.set_u16(4, team.season_wins);
                s.set_u32(5, team.rank);
                s.set_u32(6, team.arena_team_id);
            }));
            for m in members {
                stmts.push(stmt(CharStatements::UPD_ARENA_TEAM_MEMBER, |s| {
                    s.set_u16(0, m.personal_rating);
                    s.set_u16(1, m.week_games);
                    s.set_u16(2, m.week_wins);
                    s.set_u16(3, m.season_games);
                    s.set_u16(4, m.season_wins);
                    s.set_u32(5, m.arena_team_id);
                    s.set_u64(6, m.player_guid_low);
                }));
                stmts.push(stmt(CharStatements::REP_CHARACTER_ARENA_STATS, |s| {
                    s.set_u64(0, m.player_guid_low);
                    s.set_u8(1, m.bracket_slot);
                    s.set_u16(2, m.match_maker_rating);
                }));
            }
            commit_statements(&self.char_db, stmts).await
        })
    }
}

/// MariaDB implementation of [`PetStablePersistencePortLikeCpp`].
pub struct MariaDbPetStablePersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbPetStablePersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl PetStablePersistencePortLikeCpp for MariaDbPetStablePersistenceAdapterLikeCpp {
    fn load_owner_pets_like_cpp(
        &self,
        owner_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterPetPersistRowLikeCpp>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_OWNER_PETS_SQL)
                .bind(owner_guid_low)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("LOAD_OWNER_PETS_SQL: {e}"))?;
            Ok(rows
                .iter()
                .map(|r| CharacterPetPersistRowLikeCpp {
                    pet_number: get_u64(r, 0) as u32,
                    entry: get_u64(r, 1) as u32,
                    owner_guid_low,
                    model_id: get_u64(r, 2) as u32,
                    level: get_u64(r, 3) as u16,
                    exp: get_u64(r, 4) as u32,
                    react_state: get_u64(r, 5) as u8,
                    slot: get_u64(r, 6) as u8,
                    name: get_string(r, 7),
                    renamed: get_u64(r, 8) as u8,
                    cur_health: get_u64(r, 9) as u32,
                    cur_mana: get_u64(r, 10) as u32,
                    abdata: get_string(r, 11),
                    save_time: get_u64(r, 12) as u32,
                    created_by_spell: get_u64(r, 13) as u32,
                    pet_type: get_u64(r, 14) as u8,
                    specialization: get_u64(r, 15) as u16,
                })
                .collect())
        })
    }

    fn save_pet_like_cpp(
        &self,
        pet: CharacterPetPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::DEL_CHAR_PET_BY_ID, |s| {
                    s.set_u32(0, pet.pet_number);
                }),
                stmt(CharStatements::INS_PET, |s| {
                    s.set_u32(0, pet.pet_number);
                    s.set_u32(1, pet.entry);
                    s.set_u64(2, pet.owner_guid_low);
                    s.set_u32(3, pet.model_id);
                    s.set_u16(4, pet.level);
                    s.set_u32(5, pet.exp);
                    s.set_u8(6, pet.react_state);
                    s.set_u8(7, pet.slot);
                    s.set_string(8, &pet.name);
                    s.set_u8(9, pet.renamed);
                    s.set_u32(10, pet.cur_health);
                    s.set_u32(11, pet.cur_mana);
                    s.set_string(12, &pet.abdata);
                    s.set_u32(13, pet.save_time);
                    s.set_u32(14, pet.created_by_spell);
                    s.set_u8(15, pet.pet_type);
                    s.set_u16(16, pet.specialization);
                }),
            ];
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn rename_pet_like_cpp(
        &self,
        owner_guid_low: u64,
        pet_number: u32,
        new_name: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            commit_statements(
                &self.char_db,
                vec![stmt(CharStatements::UPD_CHAR_PET_NAME, |s| {
                    s.set_string(0, &new_name);
                    s.set_u64(1, owner_guid_low);
                    s.set_u32(2, pet_number);
                })],
            )
            .await
        })
    }

    fn update_pet_slot_like_cpp(
        &self,
        owner_guid_low: u64,
        pet_number: u32,
        new_slot: u8,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            commit_statements(
                &self.char_db,
                vec![stmt(CharStatements::UPD_CHAR_PET_SLOT_BY_ID, |s| {
                    s.set_u8(0, new_slot);
                    s.set_u64(1, owner_guid_low);
                    s.set_u32(2, pet_number);
                })],
            )
            .await
        })
    }

    fn swap_pet_slots_like_cpp(
        &self,
        owner_guid_low: u64,
        pet_a_number: u32,
        pet_a_new_slot: u8,
        pet_b_number: u32,
        pet_b_new_slot: u8,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::UPD_CHAR_PET_SLOT_BY_ID, |s| {
                    s.set_u8(0, pet_a_new_slot);
                    s.set_u64(1, owner_guid_low);
                    s.set_u32(2, pet_a_number);
                }),
                stmt(CharStatements::UPD_CHAR_PET_SLOT_BY_ID, |s| {
                    s.set_u8(0, pet_b_new_slot);
                    s.set_u64(1, owner_guid_low);
                    s.set_u32(2, pet_b_number);
                }),
            ];
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn delete_pet_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            // Exact C++ `Pet::DeleteFromDB` cascade (7 tables in one transaction).
            let stmts = vec![
                stmt(CharStatements::DEL_CHAR_PET_BY_ID, |s| {
                    s.set_u32(0, pet_number)
                }),
                stmt(CharStatements::DEL_CHAR_PET_DECLINEDNAME, |s| {
                    s.set_u32(0, pet_number);
                }),
                stmt(CharStatements::DEL_PET_AURA_EFFECTS, |s| {
                    s.set_u32(0, pet_number);
                }),
                stmt(CharStatements::DEL_PET_AURAS, |s| s.set_u32(0, pet_number)),
                stmt(CharStatements::DEL_PET_SPELLS, |s| s.set_u32(0, pet_number)),
                stmt(CharStatements::DEL_PET_SPELL_COOLDOWNS, |s| {
                    s.set_u32(0, pet_number);
                }),
                stmt(CharStatements::DEL_PET_SPELL_CHARGES, |s| {
                    s.set_u32(0, pet_number);
                }),
            ];
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn load_pet_spells_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetSpellPersistRowLikeCpp>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_PET_SPELLS_SQL)
                .bind(pet_number)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("LOAD_PET_SPELLS_SQL: {e}"))?;
            Ok(rows
                .iter()
                .map(|r| PetSpellPersistRowLikeCpp {
                    spell_id: get_u64(r, 0) as u32,
                    active: get_u64(r, 1) as u8,
                })
                .collect())
        })
    }

    fn save_pet_spells_like_cpp(
        &self,
        pet_number: u32,
        spells: Vec<PetSpellPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(1 + spells.len());
            stmts.push(stmt(CharStatements::DEL_PET_SPELLS, |s| {
                s.set_u32(0, pet_number);
            }));
            for sp in spells {
                stmts.push(stmt(CharStatements::INS_PET_SPELL, |s| {
                    s.set_u32(0, pet_number);
                    s.set_u32(1, sp.spell_id);
                    s.set_u8(2, sp.active);
                }));
            }
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn load_pet_auras_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetAuraPersistRowLikeCpp>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_PET_AURAS_SQL)
                .bind(pet_number)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("LOAD_PET_AURAS_SQL: {e}"))?;
            Ok(rows
                .iter()
                .map(|r| {
                    let mut caster_guid_bytes = [0u8; 16];
                    if let Ok(raw) = r.try_get::<Vec<u8>, _>(0) {
                        let len = raw.len().min(16);
                        caster_guid_bytes[..len].copy_from_slice(&raw[..len]);
                    }
                    PetAuraPersistRowLikeCpp {
                        caster_guid_bytes,
                        spell_id: get_u64(r, 1) as u32,
                        effect_mask: get_u64(r, 2) as u32,
                        recalculate_mask: get_u64(r, 3) as u32,
                        difficulty: get_u64(r, 4) as u8,
                        stack_count: get_u64(r, 5) as u8,
                        max_duration: r.try_get::<i64, _>(6).unwrap_or(0) as i32,
                        remain_time: r.try_get::<i64, _>(7).unwrap_or(0) as i32,
                        remain_charges: get_u64(r, 8) as u8,
                    }
                })
                .collect())
        })
    }

    fn save_pet_auras_like_cpp(
        &self,
        pet_number: u32,
        auras: Vec<PetAuraPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(2 + auras.len());
            stmts.push(stmt(CharStatements::DEL_PET_AURA_EFFECTS, |s| {
                s.set_u32(0, pet_number);
            }));
            stmts.push(stmt(CharStatements::DEL_PET_AURAS, |s| {
                s.set_u32(0, pet_number);
            }));
            for a in auras {
                stmts.push(stmt(CharStatements::INS_PET_AURA, |s| {
                    s.set_u32(0, pet_number);
                    s.set_bytes(1, a.caster_guid_bytes.to_vec());
                    s.set_u32(2, a.spell_id);
                    s.set_u32(3, a.effect_mask);
                    s.set_u32(4, a.recalculate_mask);
                    s.set_u8(5, a.difficulty);
                    s.set_u8(6, a.stack_count);
                    s.set_i32(7, a.max_duration);
                    s.set_i32(8, a.remain_time);
                    s.set_u8(9, a.remain_charges);
                }));
            }
            commit_statements(&self.char_db, stmts).await
        })
    }
}

/// MariaDB implementation of [`BattlegroundDataPersistencePortLikeCpp`]
/// (`character_battleground_data`, C++ `CHAR_SEL_CHARACTER_BGDATA` / `CHAR_INS_PLAYER_BGDATA` / `CHAR_DEL_PLAYER_BGDATA`).
pub struct MariaDbBattlegroundDataPersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbBattlegroundDataPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl BattlegroundDataPersistencePortLikeCpp for MariaDbBattlegroundDataPersistenceAdapterLikeCpp {
    fn load_player_bg_data_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<CharacterBgDataPersistRowLikeCpp>, String>>
    {
        Box::pin(async move {
            let row = sqlx::query(LOAD_PLAYER_BGDATA_SQL)
                .bind(player_guid_low)
                .fetch_optional(self.char_db.pool())
                .await
                .map_err(|e| format!("LOAD_PLAYER_BGDATA_SQL: {e}"))?;
            Ok(row.map(|r| CharacterBgDataPersistRowLikeCpp {
                guid_low: player_guid_low,
                instance_id: get_u64(&r, 0) as u32,
                team: get_u64(&r, 1) as u16,
                join_x: r.try_get::<f64, _>(2).unwrap_or(0.0) as f32,
                join_y: r.try_get::<f64, _>(3).unwrap_or(0.0) as f32,
                join_z: r.try_get::<f64, _>(4).unwrap_or(0.0) as f32,
                join_o: r.try_get::<f64, _>(5).unwrap_or(0.0) as f32,
                join_map_id: get_u64(&r, 6) as u16,
                taxi_start: get_u64(&r, 7) as u32,
                taxi_end: get_u64(&r, 8) as u32,
                mount_spell: get_u64(&r, 9) as u32,
                queue_id: get_u64(&r, 10),
            }))
        })
    }

    fn save_player_bg_data_like_cpp(
        &self,
        row: CharacterBgDataPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![
                stmt(CharStatements::DEL_PLAYER_BGDATA, |s| {
                    s.set_u64(0, row.guid_low);
                }),
                stmt(CharStatements::INS_PLAYER_BGDATA, |s| {
                    s.set_u64(0, row.guid_low);
                    s.set_u32(1, row.instance_id);
                    s.set_u16(2, row.team);
                    s.set_f32(3, row.join_x);
                    s.set_f32(4, row.join_y);
                    s.set_f32(5, row.join_z);
                    s.set_f32(6, row.join_o);
                    s.set_u16(7, row.join_map_id);
                    s.set_u32(8, row.taxi_start);
                    s.set_u32(9, row.taxi_end);
                    s.set_u32(10, row.mount_spell);
                    s.set_u64(11, row.queue_id);
                }),
            ];
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn delete_player_bg_data_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmts = vec![stmt(CharStatements::DEL_PLAYER_BGDATA, |s| {
                s.set_u64(0, player_guid_low);
            })];
            commit_statements(&self.char_db, stmts).await
        })
    }
}

/// MariaDB implementation of [`GlyphAndPetTalentPersistencePortLikeCpp`]
/// (`character_glyphs`, `pet_spell`, `pet_spell_cooldown`).
pub struct MariaDbGlyphAndPetTalentPersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbGlyphAndPetTalentPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl GlyphAndPetTalentPersistencePortLikeCpp for MariaDbGlyphAndPetTalentPersistenceAdapterLikeCpp {
    fn load_character_glyphs_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterGlyphPersistRowLikeCpp>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_CHARACTER_GLYPHS_SQL)
                .bind(player_guid_low)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("LOAD_CHARACTER_GLYPHS_SQL: {e}"))?;
            Ok(rows
                .iter()
                .map(|r| CharacterGlyphPersistRowLikeCpp {
                    guid_low: player_guid_low,
                    talent_group: get_u64(r, 0) as u8,
                    glyph_slot: get_u64(r, 1) as u8,
                    glyph_id: get_u64(r, 2) as u16,
                })
                .collect())
        })
    }

    fn save_character_glyphs_like_cpp(
        &self,
        player_guid_low: u64,
        glyphs: Vec<CharacterGlyphPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(1 + glyphs.len());
            stmts.push(stmt(CharStatements::DEL_CHAR_GLYPHS, |s| {
                s.set_u64(0, player_guid_low);
            }));
            for g in glyphs {
                if g.glyph_id == 0 {
                    continue;
                }
                stmts.push(stmt(CharStatements::INS_CHAR_GLYPHS, |s| {
                    s.set_u64(0, player_guid_low);
                    s.set_u8(1, g.talent_group);
                    s.set_u8(2, g.glyph_slot);
                    s.set_u16(3, g.glyph_id);
                }));
            }
            commit_statements(&self.char_db, stmts).await
        })
    }

    fn reset_pet_talents_db_like_cpp(
        &self,
        pet_number: u32,
        retained_spells: Vec<PetSpellPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut stmts = Vec::with_capacity(2 + retained_spells.len());
            stmts.push(stmt(CharStatements::DEL_PET_SPELL_COOLDOWNS, |s| {
                s.set_u32(0, pet_number);
            }));
            stmts.push(stmt(CharStatements::DEL_PET_SPELLS, |s| {
                s.set_u32(0, pet_number);
            }));
            for sp in retained_spells {
                stmts.push(stmt(CharStatements::INS_PET_SPELL, |s| {
                    s.set_u32(0, pet_number);
                    s.set_u32(1, sp.spell_id);
                    s.set_u8(2, sp.active);
                }));
            }
            commit_statements(&self.char_db, stmts).await
        })
    }
}
