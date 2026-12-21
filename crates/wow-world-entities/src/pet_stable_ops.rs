// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.44 durable Hunter Pet Stable hydration & slot-swap operations
//! wired to [`PetStablePersistencePortLikeCpp`] with strict COMMIT fences and
//! zero locks held across `.await` (`Player::SetPetSlot`, `NPCHandler.cpp`,
//! L19 / #48).

use std::sync::Arc;

use wow_entities::{MAX_ACTIVE_PETS, MAX_PET_STABLES, PetSaveMode, PetStable, PetStableInfo};
use wow_packet::packets::pet::PetStableResult;
use wow_persistence::{
    ArenaPetPersistenceOutcomeLikeCpp, CharacterPetPersistRowLikeCpp,
    PetStablePersistencePortLikeCpp,
};
use wow_world_core::session::{CharacterPetStableRowLikeCpp, HubMut};

/// C++ `StableResult` (`SharedDefines.h` / `NPCHandler.cpp`).
pub const PET_STABLE_RESULT_NOT_ENOUGH_MONEY_LIKE_CPP: u8 = 1;
pub const PET_STABLE_RESULT_INVALID_SLOT_LIKE_CPP: u8 = 3;
pub const PET_STABLE_RESULT_NO_PET_LIKE_CPP: u8 = 4;
pub const PET_STABLE_RESULT_STABLE_SUCCESS_LIKE_CPP: u8 = 8;
pub const PET_STABLE_RESULT_UNSTABLE_SUCCESS_LIKE_CPP: u8 = 9;
pub const PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP: u8 = 12;

/// Total valid active (`0..5`) + stabled (`5..205`) slots (`PET_SAVE_LAST_STABLE_SLOT`).
pub const PET_STABLE_TOTAL_SLOTS_LIKE_CPP: u8 = (MAX_ACTIVE_PETS + MAX_PET_STABLES) as u8;

/// Convert a persisted `character_pet` row into the canonical [`CharacterPetStableRowLikeCpp`]
/// consumed by `HubMut::load_represented_pet_stable_rows_like_cpp`.
#[must_use]
pub fn persist_row_to_stable_row_like_cpp(
    row: CharacterPetPersistRowLikeCpp,
) -> CharacterPetStableRowLikeCpp {
    CharacterPetStableRowLikeCpp {
        pet_number: row.pet_number,
        creature_id: row.entry,
        display_id: row.model_id,
        level: u8::try_from(row.level.min(u16::from(u8::MAX))).unwrap_or(1),
        experience: row.exp,
        react_state: row.react_state,
        slot: i16::from(row.slot),
        name: row.name,
        was_renamed: row.renamed != 0,
        health: row.cur_health,
        mana: row.cur_mana,
        action_bar: row.abdata,
        last_save_time: row.save_time,
        created_by_spell_id: row.created_by_spell,
        pet_type: row.pet_type,
        specialization_id: row.specialization,
    }
}

fn slot_ref(stable: &PetStable, slot: u8) -> Option<&PetStableInfo> {
    let idx = usize::from(slot);
    if idx < MAX_ACTIVE_PETS {
        stable.active_pets.get(idx).and_then(Option::as_ref)
    } else {
        let stable_idx = idx - MAX_ACTIVE_PETS;
        stable.stabled_pets.get(stable_idx).and_then(Option::as_ref)
    }
}

fn slot_take(stable: &mut PetStable, slot: u8) -> Option<PetStableInfo> {
    let idx = usize::from(slot);
    if idx < MAX_ACTIVE_PETS {
        stable.active_pets.get_mut(idx).and_then(Option::take)
    } else {
        let stable_idx = idx - MAX_ACTIVE_PETS;
        stable
            .stabled_pets
            .get_mut(stable_idx)
            .and_then(Option::take)
    }
}

fn slot_put(stable: &mut PetStable, slot: u8, info: Option<PetStableInfo>) {
    let idx = usize::from(slot);
    if idx < MAX_ACTIVE_PETS {
        if stable.active_pets.len() <= idx {
            stable.active_pets.resize_with(idx + 1, || None);
        }
        stable.active_pets[idx] = info;
    } else {
        let stable_idx = idx - MAX_ACTIVE_PETS;
        if stable.stabled_pets.len() <= stable_idx {
            stable.stabled_pets.resize_with(stable_idx + 1, || None);
        }
        stable.stabled_pets[stable_idx] = info;
    }
}

fn find_pet_slot(stable: &PetStable, pet_number: u32) -> Option<u8> {
    if let Some(idx) = stable
        .active_pets
        .iter()
        .position(|p| p.as_ref().is_some_and(|i| i.pet_number == pet_number))
    {
        return u8::try_from(idx).ok();
    }
    if let Some(idx) = stable
        .stabled_pets
        .iter()
        .position(|p| p.as_ref().is_some_and(|i| i.pet_number == pet_number))
    {
        return u8::try_from(MAX_ACTIVE_PETS + idx).ok();
    }
    None
}

/// Durably move or swap `pet_number` into `dest_slot` (`0..205`) using `port`
/// before mutating `stable` (strict COMMIT fence; zero locks held across `.await`).
pub async fn set_pet_slot_with_port_like_cpp(
    stable: &mut PetStable,
    port: Option<&dyn PetStablePersistencePortLikeCpp>,
    owner_guid_low: u64,
    pet_number: u32,
    dest_slot: u8,
) -> u8 {
    if dest_slot >= PET_STABLE_TOTAL_SLOTS_LIKE_CPP {
        return PET_STABLE_RESULT_INVALID_SLOT_LIKE_CPP;
    }
    let Some(src_slot) = find_pet_slot(stable, pet_number) else {
        return PET_STABLE_RESULT_NO_PET_LIKE_CPP;
    };
    let dest_is_active = PetSaveMode::is_active_slot(i16::from(dest_slot));
    let success_code = if dest_is_active {
        PET_STABLE_RESULT_UNSTABLE_SUCCESS_LIKE_CPP
    } else {
        PET_STABLE_RESULT_STABLE_SUCCESS_LIKE_CPP
    };
    if src_slot == dest_slot {
        return success_code;
    }

    let occupant_pet_number = slot_ref(stable, dest_slot).map(|p| p.pet_number);

    if let Some(db) = port {
        let outcome = if let Some(other_pet_number) = occupant_pet_number {
            db.swap_pet_slots_like_cpp(
                owner_guid_low,
                pet_number,
                dest_slot,
                other_pet_number,
                src_slot,
            )
            .await
        } else {
            db.update_pet_slot_like_cpp(owner_guid_low, pet_number, dest_slot)
                .await
        };
        if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
            return PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP;
        }
    }

    // Commit in-memory canonical PetStable mutation ONLY after DB COMMIT succeeded.
    let moving = slot_take(stable, src_slot);
    let displaced = slot_take(stable, dest_slot);
    slot_put(stable, dest_slot, moving);
    slot_put(stable, src_slot, displaced);

    if let Some(cur_idx) = stable.current_pet_index {
        let cur_u8 = cur_idx as u8;
        if cur_u8 == src_slot {
            stable.current_pet_index = dest_is_active.then_some(u32::from(dest_slot));
        } else if cur_u8 == dest_slot {
            stable.current_pet_index =
                PetSaveMode::is_active_slot(i16::from(src_slot)).then_some(u32::from(src_slot));
        }
    }

    success_code
}

/// Hydrate a live session's canonical [`PetStable`] from MariaDB via
/// `SessionDirectory::pet_stable_persistence` (no lock held across `.await`).
pub async fn hydrate_player_pet_stable_from_db_like_cpp(
    hub: &mut HubMut<'_>,
    summoned_pet_number: u32,
) -> Result<usize, String> {
    let Some(player_guid) = hub.core.player_guid() else {
        return Ok(0);
    };
    let Some(port) = hub.core.directory.pet_stable_persistence.clone() else {
        return Ok(0);
    };
    let owner_guid_low = player_guid.counter() as u64;
    let rows = port.load_owner_pets_like_cpp(owner_guid_low).await?;
    let stable_rows = rows.into_iter().map(persist_row_to_stable_row_like_cpp);
    Ok(hub.load_represented_pet_stable_rows_like_cpp(summoned_pet_number, stable_rows))
}

/// Execute `Player::SetPetSlot` on a live session with durable MariaDB persistence
/// and publish `SMSG_PET_STABLE_RESULT` (`0x2593`).
pub async fn set_pet_slot_durable_like_cpp(
    hub: &mut HubMut<'_>,
    pet_number: u32,
    dest_slot: u8,
) -> u8 {
    let Some(player_guid) = hub.core.player_guid() else {
        hub.core.send_packet(&PetStableResult {
            result: PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP,
        });
        return PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP;
    };
    let owner_guid_low = player_guid.counter() as u64;
    let port: Option<Arc<dyn PetStablePersistencePortLikeCpp>> =
        hub.core.directory.pet_stable_persistence.clone();

    let Some(mut stable) = hub
        .shared()
        .player_pet_lifecycle_state_snapshot_like_cpp()
        .map(|s| s.stable)
    else {
        hub.core.send_packet(&PetStableResult {
            result: PET_STABLE_RESULT_NO_PET_LIKE_CPP,
        });
        return PET_STABLE_RESULT_NO_PET_LIKE_CPP;
    };

    let result = set_pet_slot_with_port_like_cpp(
        &mut stable,
        port.as_deref(),
        owner_guid_low,
        pet_number,
        dest_slot,
    )
    .await;

    if matches!(
        result,
        PET_STABLE_RESULT_STABLE_SUCCESS_LIKE_CPP | PET_STABLE_RESULT_UNSTABLE_SUCCESS_LIKE_CPP
    ) {
        hub.set_represented_pet_stable_like_cpp(stable);
    }
    hub.core.send_packet(&PetStableResult { result });
    result
}

// ============================================================================
// WotLK 3.4.3 Hunter Pet Talent Progression & Reset Engine (`Pet.cpp`)
// ============================================================================

/// Exact WotLK 3.4.3 `Pet::GetMaxTalentPointsForLevel`:
/// 0 below level 20, `(level - 16) / 4` (1 at 20 .. 16 at 80), plus +4 for Beast Mastery (`53270`).
#[must_use]
pub const fn pet_max_talent_points_for_level_like_cpp(
    pet_level: u8,
    has_beast_mastery: bool,
) -> u8 {
    let base = if pet_level < 20 {
        0
    } else {
        (pet_level.saturating_sub(16)) / 4
    };
    let bonus = if has_beast_mastery && pet_level >= 20 {
        4
    } else {
        0
    };
    base.saturating_add(bonus)
}

/// Exact WotLK 3.4.3 `Pet::resetTalentsCost` scaling table (10s -> 50s -> 1g -> ... -> 10g cap).
#[must_use]
pub const fn pet_talent_reset_cost_copper_like_cpp(reset_count: u32) -> u32 {
    match reset_count {
        0 => 1_000,   // 10s
        1 => 5_000,   // 50s
        2 => 10_000,  // 1g
        3 => 20_000,  // 2g
        4 => 30_000,  // 3g
        5 => 40_000,  // 4g
        6 => 50_000,  // 5g
        7 => 60_000,  // 6g
        8 => 70_000,  // 7g
        9 => 80_000,  // 8g
        10 => 90_000, // 9g
        _ => 100_000, // 10g cap
    }
}

/// Canonical per-pet learned talent tracker (`Pet::_learnPetTalent` / `Pet::resetTalents`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetTalentStateLikeCpp {
    /// `(talent_id, current_rank, spell_id)` entries learned by this pet.
    pub learned: Vec<(u32, u8, u32)>,
    pub reset_count: u32,
}

impl PetTalentStateLikeCpp {
    #[must_use]
    pub fn spent_points_like_cpp(&self) -> u8 {
        self.learned
            .iter()
            .fold(0u8, |acc, &(_, rank, _)| acc.saturating_add(rank))
    }

    #[must_use]
    pub fn remaining_points_like_cpp(&self, pet_level: u8, has_beast_mastery: bool) -> u8 {
        pet_max_talent_points_for_level_like_cpp(pet_level, has_beast_mastery)
            .saturating_sub(self.spent_points_like_cpp())
    }

    /// Learn `new_rank` (1-based) of `talent_id` granting `spell_id` if within WotLK point cap.
    /// Returns `Some(replaced_prev_spell_id)` on success, `None` if rejected.
    pub fn learn_talent_rank_like_cpp(
        &mut self,
        talent_id: u32,
        new_rank: u8,
        spell_id: u32,
        pet_level: u8,
        has_beast_mastery: bool,
    ) -> Option<Option<u32>> {
        if talent_id == 0 || new_rank == 0 || spell_id == 0 {
            return None;
        }
        let max_pts = pet_max_talent_points_for_level_like_cpp(pet_level, has_beast_mastery);
        let current_spent = self.spent_points_like_cpp();
        if let Some(existing) = self.learned.iter_mut().find(|row| row.0 == talent_id) {
            if new_rank <= existing.1 {
                return None;
            }
            let delta = new_rank - existing.1;
            if current_spent.saturating_add(delta) > max_pts {
                return None;
            }
            let prev_spell = existing.2;
            existing.1 = new_rank;
            existing.2 = spell_id;
            Some(Some(prev_spell))
        } else {
            if current_spent.saturating_add(new_rank) > max_pts {
                return None;
            }
            self.learned.push((talent_id, new_rank, spell_id));
            Some(None)
        }
    }

    /// Reset all learned pet talents; returns removed talent spell IDs and increments `reset_count`.
    pub fn reset_talents_like_cpp(&mut self, increment_reset_cost: bool) -> Vec<u32> {
        let removed: Vec<u32> = self.learned.drain(..).map(|(_, _, spell)| spell).collect();
        if !removed.is_empty() && increment_reset_cost {
            self.reset_count = self.reset_count.saturating_add(1);
        }
        removed
    }
}

/// Reset all learned pet talents on `talent_state` and persist the retained spell list via
/// `GlyphAndPetTalentPersistencePortLikeCpp::reset_pet_talents_db_like_cpp` strictly outside
/// any entity/map lock (`Pet::resetTalents`, `Pet.cpp`).
///
/// Honors the COMMIT fence: if the persistence port returns `DefinitelyRolledBack`,
/// `talent_state` is left unchanged and no removed talent spells are reported.
pub async fn reset_pet_talents_and_persist_like_cpp(
    pet_number: u32,
    talent_state: &mut PetTalentStateLikeCpp,
    retained_spells: Vec<wow_persistence::PetSpellPersistRowLikeCpp>,
    increment_reset_cost: bool,
    port: Option<&std::sync::Arc<dyn wow_persistence::GlyphAndPetTalentPersistencePortLikeCpp>>,
) -> (
    Vec<u32>,
    Option<wow_persistence::ArenaPetPersistenceOutcomeLikeCpp>,
) {
    let outcome = if let Some(port) = port {
        let outcome = port
            .reset_pet_talents_db_like_cpp(pet_number, retained_spells)
            .await;
        if matches!(
            outcome,
            wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. }
        ) {
            return (Vec::new(), Some(outcome));
        }
        Some(outcome)
    } else {
        None
    };
    let removed = talent_state.reset_talents_like_cpp(increment_reset_cost);
    (removed, outcome)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use wow_persistence::{
        PersistenceFutureLikeCpp, PetAuraPersistRowLikeCpp, PetSpellPersistRowLikeCpp,
    };

    use super::*;

    struct MockPetStablePort {
        fail_writes: bool,
        ops: Mutex<Vec<String>>,
    }

    impl PetStablePersistencePortLikeCpp for MockPetStablePort {
        fn load_owner_pets_like_cpp(
            &self,
            _owner_guid_low: u64,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterPetPersistRowLikeCpp>, String>>
        {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn save_pet_like_cpp(
            &self,
            _pet: CharacterPetPersistRowLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
        }

        fn rename_pet_like_cpp(
            &self,
            _owner_guid_low: u64,
            _pet_number: u32,
            _new_name: String,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
        }

        fn update_pet_slot_like_cpp(
            &self,
            owner_guid_low: u64,
            pet_number: u32,
            new_slot: u8,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            let fail = self.fail_writes;
            self.ops
                .lock()
                .unwrap()
                .push(format!("move:{owner_guid_low}:{pet_number}->{new_slot}"));
            Box::pin(async move {
                if fail {
                    ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: "injected failure".into(),
                    }
                } else {
                    ArenaPetPersistenceOutcomeLikeCpp::Committed
                }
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
            let fail = self.fail_writes;
            self.ops.lock().unwrap().push(format!(
                "swap:{owner_guid_low}:{pet_a_number}->{pet_a_new_slot},{pet_b_number}->{pet_b_new_slot}"
            ));
            Box::pin(async move {
                if fail {
                    ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: "injected swap failure".into(),
                    }
                } else {
                    ArenaPetPersistenceOutcomeLikeCpp::Committed
                }
            })
        }

        fn delete_pet_like_cpp(
            &self,
            _pet_number: u32,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
        }

        fn load_pet_spells_like_cpp(
            &self,
            _pet_number: u32,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetSpellPersistRowLikeCpp>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn save_pet_spells_like_cpp(
            &self,
            _pet_number: u32,
            _spells: Vec<PetSpellPersistRowLikeCpp>,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
        }

        fn load_pet_auras_like_cpp(
            &self,
            _pet_number: u32,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetAuraPersistRowLikeCpp>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn save_pet_auras_like_cpp(
            &self,
            _pet_number: u32,
            _auras: Vec<PetAuraPersistRowLikeCpp>,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn pet_stable_move_swap_and_rollback_commit_fence_match_cpp() {
        let mut stable = PetStable::default();
        stable.active_pets.push(Some(PetStableInfo {
            pet_number: 101,
            name: "Wolf".into(),
            ..PetStableInfo::default()
        }));
        stable.stabled_pets.push(Some(PetStableInfo {
            pet_number: 202,
            name: "Cat".into(),
            ..PetStableInfo::default()
        }));
        stable.current_pet_index = Some(0);

        let port = MockPetStablePort {
            fail_writes: false,
            ops: Mutex::new(Vec::new()),
        };

        // Move active pet 101 (slot 0) to empty stable slot 6 -> STABLE_SUCCESS, current_pet_index cleared.
        let r1 = set_pet_slot_with_port_like_cpp(&mut stable, Some(&port), 77, 101, 6).await;
        assert_eq!(r1, PET_STABLE_RESULT_STABLE_SUCCESS_LIKE_CPP);
        assert!(stable.active_pets[0].is_none());
        assert_eq!(stable.stabled_pets[1].as_ref().unwrap().pet_number, 101);
        assert_eq!(stable.current_pet_index, None);

        // Swap pet 202 (stable slot 5) with pet 101 (stable slot 6) -> atomic swap_pet_slots_like_cpp.
        let r2 = set_pet_slot_with_port_like_cpp(&mut stable, Some(&port), 77, 202, 6).await;
        assert_eq!(r2, PET_STABLE_RESULT_STABLE_SUCCESS_LIKE_CPP);
        assert_eq!(stable.stabled_pets[0].as_ref().unwrap().pet_number, 101);
        assert_eq!(stable.stabled_pets[1].as_ref().unwrap().pet_number, 202);
        assert_eq!(
            *port.ops.lock().unwrap(),
            vec!["move:77:101->6", "swap:77:202->6,101->5"]
        );

        // Rolled-back DB write must NOT mutate in-memory PetStable!
        let fail_port = MockPetStablePort {
            fail_writes: true,
            ops: Mutex::new(Vec::new()),
        };
        let r3 = set_pet_slot_with_port_like_cpp(&mut stable, Some(&fail_port), 77, 202, 0).await;
        assert_eq!(r3, PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP);
        assert!(stable.active_pets[0].is_none());
        assert_eq!(stable.stabled_pets[1].as_ref().unwrap().pet_number, 202);
    }

    #[test]
    fn wotlk_pet_talent_points_learning_and_reset_cost_match_cpp() {
        assert_eq!(pet_max_talent_points_for_level_like_cpp(19, false), 0);
        assert_eq!(pet_max_talent_points_for_level_like_cpp(20, false), 1);
        assert_eq!(pet_max_talent_points_for_level_like_cpp(80, false), 16);
        assert_eq!(pet_max_talent_points_for_level_like_cpp(80, true), 20);
        assert_eq!(pet_talent_reset_cost_copper_like_cpp(0), 1_000);
        assert_eq!(pet_talent_reset_cost_copper_like_cpp(2), 10_000);
        assert_eq!(pet_talent_reset_cost_copper_like_cpp(99), 100_000);

        let mut talents = PetTalentStateLikeCpp::default();
        assert_eq!(
            talents.learn_talent_rank_like_cpp(2100, 1, 53_182, 20, false),
            Some(None)
        );
        // Level 20 without BM only has 1 point -> rank 2 rejected.
        assert_eq!(
            talents.learn_talent_rank_like_cpp(2100, 2, 53_183, 20, false),
            None
        );
        // At level 80, rank 2 upgrades cleanly returning replaced spell 53182.
        assert_eq!(
            talents.learn_talent_rank_like_cpp(2100, 2, 53_183, 80, true),
            Some(Some(53_182))
        );
        assert_eq!(talents.spent_points_like_cpp(), 2);
        assert_eq!(talents.remaining_points_like_cpp(80, true), 18);
        let removed = talents.reset_talents_like_cpp(true);
        assert_eq!(removed, vec![53_183]);
        assert_eq!(talents.reset_count, 1);
        assert_eq!(talents.spent_points_like_cpp(), 0);
    }
}
