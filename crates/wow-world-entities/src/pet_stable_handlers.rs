// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Hunter Stable, Pet Talent, and Warden3 packet handlers (`3.4.3.54261`, Track A):
//! - `CMSG_STABLE_PET` (`0x3168`) -> `SMSG_PET_STABLE_RESULT` (`0x2593`)
//! - `CMSG_UNSTABLE_PET` (`0x3169`) -> `SMSG_PET_STABLE_RESULT` (`0x2593`)
//! - `CMSG_STABLE_SWAP_PET` (`0x316A`) -> `SMSG_PET_STABLE_RESULT` (`0x2593`)
//! - `CMSG_PET_LEARN_TALENT` (`0x3554`)
//! - `CMSG_LEARN_PREVIEW_TALENTS_PET` (`0x3555`)
//! - `CMSG_WARDEN3_DATA` (`0x35ED`) -> [`WardenBoundaryStateLikeCpp`]
//!
//! Warden3 module binaries are RSA-signed by Blizzard and cannot be forged
//! server-side; this boundary cleanly decodes `3.4.3.54261` frames (`warden_token`
//! + bounded payload) and dispatches through `wow_anticheat::handle_warden_data_like_cpp`
//! without ever disconnecting the session (`Warden.cpp:268-274`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use tracing::{debug, warn};
use wow_anticheat::{
    WardenBoundaryStateLikeCpp, WardenDataDispatchOutcomeLikeCpp, handle_warden_data_like_cpp,
};
use wow_core::ObjectGuid;
use wow_data::TalentStore;
use wow_entities::{
    ActiveState, MAX_ACTIVE_PETS, MAX_PET_STABLES, PetSpellState, PetSpellType, PetStable,
};
use wow_packet::packets::track_a_pet_pvp::{
    LearnPreviewTalentsPetPkt, PetLearnTalentPkt, PetStableResultPkt, StablePetPkt,
    StableSwapPetPkt, UnstablePetPkt,
};
use wow_packet::packets::warden::WardenData;
use wow_packet::{ClientPacket, WorldPacket};
use wow_persistence::{ArenaPetPersistenceOutcomeLikeCpp, PetSpellPersistRowLikeCpp};

use crate::combat_handlers::CombatHandlerCxLikeCpp;
use crate::pet_stable_ops::{
    PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP, PET_STABLE_RESULT_INVALID_SLOT_LIKE_CPP,
    PET_STABLE_RESULT_NO_PET_LIKE_CPP, PetTalentStateLikeCpp, set_pet_slot_durable_like_cpp,
};

/// Hunter Beast Mastery 51-point talent granting +4 pet talent points (`Pet.cpp`).
pub const SPELL_HUNTER_BEAST_MASTERY_LIKE_CPP: i32 = 53_270;

static PET_TALENT_TRACKER: LazyLock<Mutex<HashMap<(ObjectGuid, u32), PetTalentStateLikeCpp>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static WARDEN_BOUNDARY_STATES: LazyLock<Mutex<HashMap<u32, WardenBoundaryStateLikeCpp>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Enable or disable the per-account Warden3 boundary state (defaults to inactive).
pub fn set_warden_boundary_active_like_cpp(account_id: u32, active: bool) {
    if let Ok(mut guard) = WARDEN_BOUNDARY_STATES.lock() {
        guard.entry(account_id).or_default().active = active;
    }
}

/// Snapshot the per-account [`WardenBoundaryStateLikeCpp`] counters.
#[must_use]
pub fn warden_boundary_snapshot_like_cpp(account_id: u32) -> WardenBoundaryStateLikeCpp {
    WARDEN_BOUNDARY_STATES
        .lock()
        .ok()
        .and_then(|guard| guard.get(&account_id).copied())
        .unwrap_or_default()
}

/// Find the current active pet number to move into the stable on `CMSG_STABLE_PET`.
#[must_use]
pub fn select_active_pet_number_for_stable_like_cpp(stable: &PetStable) -> Option<u32> {
    stable
        .current_pet_index
        .and_then(|idx| stable.active_pets.get(idx as usize))
        .and_then(Option::as_ref)
        .or_else(|| stable.active_pets.iter().flatten().next())
        .map(|info| info.pet_number)
}

/// Find the first unoccupied stabled slot (`MAX_ACTIVE_PETS .. MAX_ACTIVE_PETS + MAX_PET_STABLES`).
#[must_use]
pub fn find_first_empty_stabled_slot_like_cpp(stable: &PetStable) -> Option<u8> {
    for rel in 0..MAX_PET_STABLES {
        let occupied = stable.stabled_pets.get(rel).is_some_and(Option::is_some);
        if !occupied {
            return u8::try_from(MAX_ACTIVE_PETS + rel).ok();
        }
    }
    None
}

/// Find the first unoccupied active slot (`0 .. MAX_ACTIVE_PETS`).
#[must_use]
pub fn find_first_empty_active_slot_like_cpp(stable: &PetStable) -> Option<u8> {
    for idx in 0..MAX_ACTIVE_PETS {
        let occupied = stable.active_pets.get(idx).is_some_and(Option::is_some);
        if !occupied {
            return u8::try_from(idx).ok();
        }
    }
    None
}

/// Resolve a 0-based wire pet talent rank to `(1-based rank, spell_id)` using `TalentStore`.
#[must_use]
pub fn resolve_pet_talent_spell_like_cpp(
    talent_store: &TalentStore,
    talent_id: u32,
    rank_zero_based: u16,
) -> Option<(u8, u32)> {
    let talent = talent_store.get(talent_id)?;
    let rank_idx = usize::from(rank_zero_based);
    if rank_idx >= talent.spell_rank.len() {
        return None;
    }
    let raw = talent.spell_rank[rank_idx];
    let spell_id = if raw > 0 {
        raw as u32
    } else if rank_idx == 0 && talent.spell_id > 0 {
        talent.spell_id as u32
    } else {
        return None;
    };
    let rank_one_based = u8::try_from(rank_idx + 1).ok()?;
    Some((rank_one_based, spell_id))
}

impl<'a> CombatHandlerCxLikeCpp<'a> {
    fn send_stable_result_like_cpp(&self, result: u8) {
        self.hub
            .shared()
            .core
            .send_packet(&PetStableResultPkt { result });
    }

    fn snapshot_pet_stable_or_send_no_pet_like_cpp(&self) -> Option<PetStable> {
        match self
            .hub
            .shared()
            .player_pet_lifecycle_state_snapshot_like_cpp()
        {
            Some(state) => Some(state.stable),
            None => {
                self.send_stable_result_like_cpp(PET_STABLE_RESULT_NO_PET_LIKE_CPP);
                None
            }
        }
    }

    /// `CMSG_STABLE_PET` (`0x3168`, `0x140760e10`) -> `SMSG_PET_STABLE_RESULT` (`0x2593`).
    pub async fn handle_stable_pet(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = StablePetPkt::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "StablePet parse failed"
            );
            return;
        };
        if req.stable_master_guid.is_empty() {
            self.send_stable_result_like_cpp(PET_STABLE_RESULT_INTERNAL_ERROR_LIKE_CPP);
            return;
        }
        let Some(stable) = self.snapshot_pet_stable_or_send_no_pet_like_cpp() else {
            return;
        };
        let Some(pet_number) = select_active_pet_number_for_stable_like_cpp(&stable) else {
            self.send_stable_result_like_cpp(PET_STABLE_RESULT_NO_PET_LIKE_CPP);
            return;
        };
        let Some(dest_slot) = find_first_empty_stabled_slot_like_cpp(&stable) else {
            self.send_stable_result_like_cpp(PET_STABLE_RESULT_INVALID_SLOT_LIKE_CPP);
            return;
        };
        let _ = set_pet_slot_durable_like_cpp(&mut self.hub, pet_number, dest_slot).await;
    }

    /// `CMSG_UNSTABLE_PET` (`0x3169`, `0x140761490`) -> `SMSG_PET_STABLE_RESULT` (`0x2593`).
    pub async fn handle_unstable_pet(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = UnstablePetPkt::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "UnstablePet parse failed"
            );
            return;
        };
        if req.stable_master_guid.is_empty() || req.pet_number == 0 {
            self.send_stable_result_like_cpp(PET_STABLE_RESULT_NO_PET_LIKE_CPP);
            return;
        }
        let Some(stable) = self.snapshot_pet_stable_or_send_no_pet_like_cpp() else {
            return;
        };
        let Some(dest_slot) = find_first_empty_active_slot_like_cpp(&stable) else {
            self.send_stable_result_like_cpp(PET_STABLE_RESULT_INVALID_SLOT_LIKE_CPP);
            return;
        };
        let _ = set_pet_slot_durable_like_cpp(&mut self.hub, req.pet_number, dest_slot).await;
    }

    /// `CMSG_STABLE_SWAP_PET` (`0x316A`, `0x140761020`) -> `SMSG_PET_STABLE_RESULT` (`0x2593`).
    pub async fn handle_stable_swap_pet(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = StableSwapPetPkt::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "StableSwapPet parse failed"
            );
            return;
        };
        if req.stable_master_guid.is_empty() || req.pet_number == 0 {
            self.send_stable_result_like_cpp(PET_STABLE_RESULT_NO_PET_LIKE_CPP);
            return;
        }
        let Some(stable) = self.snapshot_pet_stable_or_send_no_pet_like_cpp() else {
            return;
        };
        let active_slot = stable
            .current_pet_index
            .filter(|&idx| (idx as usize) < MAX_ACTIVE_PETS)
            .unwrap_or(0) as u8;
        let _ = set_pet_slot_durable_like_cpp(&mut self.hub, req.pet_number, active_slot).await;
    }

    async fn apply_pet_talent_requests_like_cpp(
        &mut self,
        pet_guid: ObjectGuid,
        requests: &[(u32, u16)],
    ) {
        if pet_guid.is_empty() || requests.is_empty() {
            return;
        }
        let Some(owner_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some((owns_pet, has_beast_mastery)) =
            self.hub.shared().core.with_owned_player_like_cpp(|player| {
                let owns = player.unit().subsystems().control.pet_guid() == pet_guid;
                let runtime = player.spell_runtime_like_cpp();
                let bm = runtime
                    .rows_like_cpp()
                    .contains_key(&SPELL_HUNTER_BEAST_MASTERY_LIKE_CPP)
                    || runtime
                        .known_spells_like_cpp()
                        .contains(&SPELL_HUNTER_BEAST_MASTERY_LIKE_CPP);
                (owns, bm)
            })
        else {
            return;
        };
        if !owns_pet {
            return;
        }
        let Some(talent_store) = self.hub.shared().catalogs.talent_store().cloned() else {
            return;
        };

        let resolved: Vec<(u32, u8, u32)> = requests
            .iter()
            .filter_map(|&(talent_id, rank_zero)| {
                let (rank_one, spell_id) =
                    resolve_pet_talent_spell_like_cpp(&talent_store, talent_id, rank_zero)?;
                Some((talent_id, rank_one, spell_id))
            })
            .collect();
        if resolved.is_empty() {
            return;
        }

        // Snapshot canonical pet level, pet_number, and current active spells under one short lock.
        let Some((pet_level, pet_number, existing_spells)) = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
                let level = pet.creature().level();
                let number = pet
                    .creature()
                    .unit()
                    .subsystems()
                    .control
                    .charm_info
                    .as_ref()
                    .map_or(0, |ci| ci.pet_number);
                let spells: Vec<(u32, u8)> = pet
                    .spells()
                    .iter()
                    .filter(|(_, s)| s.state != PetSpellState::Removed)
                    .map(|(&id, s)| (id, s.active as u8))
                    .collect();
                (level, number, spells)
            })
        else {
            return;
        };

        // Plan talent transitions against a reconciled copy of PetTalentStateLikeCpp.
        let mut planned_state = PET_TALENT_TRACKER
            .lock()
            .ok()
            .and_then(|g| g.get(&(owner_guid, pet_number)).cloned())
            .unwrap_or_default();
        planned_state.learned.retain(|&(_, _, spell_id)| {
            existing_spells.iter().any(|&(known, _)| known == spell_id)
        });

        let mut applied: Vec<(Option<u32>, u32)> = Vec::new();
        for (talent_id, rank_one, spell_id) in resolved {
            if let Some(prev_spell) = planned_state.learn_talent_rank_like_cpp(
                talent_id,
                rank_one,
                spell_id,
                pet_level,
                has_beast_mastery,
            ) {
                applied.push((prev_spell, spell_id));
            }
        }
        if applied.is_empty() {
            return;
        }

        // Build proposed persisted spell list and honor strict COMMIT fence BEFORE mutating Pet.
        if let Some(port) = self
            .hub
            .shared()
            .core
            .directory
            .pet_stable_persistence
            .clone()
            && pet_number != 0
        {
            let mut proposed = existing_spells;
            for &(prev_spell, new_spell) in &applied {
                if let Some(prev) = prev_spell {
                    proposed.retain(|&(id, _)| id != prev);
                }
                if !proposed.iter().any(|&(id, _)| id == new_spell) {
                    proposed.push((new_spell, ActiveState::Decide as u8));
                }
            }
            let rows: Vec<PetSpellPersistRowLikeCpp> = proposed
                .into_iter()
                .map(|(spell_id, active)| PetSpellPersistRowLikeCpp { spell_id, active })
                .collect();
            let outcome = port.save_pet_spells_like_cpp(pet_number, rows).await;
            if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
                warn!(
                    account = self.hub.shared().core.account_id,
                    pet_number, "pet talent save rolled back; canonical pet spells unchanged"
                );
                return;
            }
        }

        let mutated = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
                for &(prev_spell, new_spell) in &applied {
                    if let Some(prev) = prev_spell {
                        let _ = pet.remove_spell(prev);
                    }
                    let _ = pet.add_spell(
                        new_spell,
                        ActiveState::Decide,
                        PetSpellState::New,
                        PetSpellType::Talent,
                    );
                }
                true
            })
            .unwrap_or(false);
        if mutated && let Ok(mut guard) = PET_TALENT_TRACKER.lock() {
            guard.insert((owner_guid, pet_number), planned_state);
        }
    }

    /// `CMSG_PET_LEARN_TALENT` (`0x3554`, `0x14075e4e0`).
    pub async fn handle_pet_learn_talent(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = PetLearnTalentPkt::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "PetLearnTalent parse failed"
            );
            return;
        };
        self.apply_pet_talent_requests_like_cpp(req.pet_guid, &[(req.talent_id, req.rank)])
            .await;
    }

    /// `CMSG_LEARN_PREVIEW_TALENTS_PET` (`0x3555`, `0x14075e530`).
    pub async fn handle_learn_preview_talents_pet(&mut self, mut pkt: WorldPacket) {
        let Ok(req) = LearnPreviewTalentsPetPkt::read(&mut pkt) else {
            warn!(
                account = self.hub.shared().core.account_id,
                "LearnPreviewTalentsPet parse failed"
            );
            return;
        };
        let pairs: Vec<(u32, u16)> = req
            .talents
            .into_iter()
            .map(|t| (t.talent_id, u16::from(t.rank)))
            .collect();
        self.apply_pet_talent_requests_like_cpp(req.pet_guid, &pairs)
            .await;
    }

    /// `CMSG_WARDEN3_DATA` (`0x35ED`, `0x14076a220`) dispatched through
    /// [`handle_warden_data_like_cpp`] (explicit Blizzard-signed module boundary).
    pub async fn handle_warden3_data(&mut self, mut pkt: WorldPacket) {
        let account_id = self.hub.shared().core.account_id;
        let Ok(req) = WardenData::read(&mut pkt) else {
            warn!(account = account_id, "Warden3Data parse failed");
            return;
        };
        let outcome = if let Ok(mut guard) = WARDEN_BOUNDARY_STATES.lock() {
            handle_warden_data_like_cpp(guard.entry(account_id).or_default(), &req.data)
        } else {
            WardenDataDispatchOutcomeLikeCpp::IgnoredInactive
        };
        debug!(
            account = account_id,
            warden_token = req.warden_token,
            payload_len = req.data.len(),
            ?outcome,
            "CMSG_WARDEN3_DATA processed"
        );
    }
}

#[cfg(test)]
mod tests {
    use wow_data::TalentEntry;
    use wow_entities::PetStableInfo;

    use super::*;

    #[test]
    fn stable_slot_selection_helpers_cover_active_stabled_and_full_cases() {
        let mut stable = PetStable::default();
        assert_eq!(select_active_pet_number_for_stable_like_cpp(&stable), None);
        assert_eq!(find_first_empty_active_slot_like_cpp(&stable), Some(0));
        assert_eq!(
            find_first_empty_stabled_slot_like_cpp(&stable),
            Some(MAX_ACTIVE_PETS as u8)
        );

        stable.active_pets.push(Some(PetStableInfo {
            pet_number: 11,
            ..PetStableInfo::default()
        }));
        stable.active_pets.push(Some(PetStableInfo {
            pet_number: 22,
            ..PetStableInfo::default()
        }));
        stable.current_pet_index = Some(1);
        assert_eq!(
            select_active_pet_number_for_stable_like_cpp(&stable),
            Some(22)
        );
        assert_eq!(find_first_empty_active_slot_like_cpp(&stable), Some(2));

        stable.stabled_pets.push(Some(PetStableInfo {
            pet_number: 33,
            ..PetStableInfo::default()
        }));
        assert_eq!(
            find_first_empty_stabled_slot_like_cpp(&stable),
            Some((MAX_ACTIVE_PETS + 1) as u8)
        );
    }

    fn talent_entry(id: u32, spell_id: i32, spell_rank: [i32; 9]) -> TalentEntry {
        TalentEntry {
            id,
            description: String::new(),
            tier_id: 0,
            flags: 0,
            column_index: 0,
            tab_id: 410,
            class_id: 0,
            spec_id: 0,
            spell_id,
            overrides_spell_id: 0,
            required_spell_id: 0,
            category_mask: [0; 2],
            spell_rank,
            prereq_talent: [0; 3],
            prereq_rank: [0; 3],
        }
    }

    #[test]
    fn pet_talent_spell_resolution_maps_zero_based_rank_and_fallback() {
        let store = TalentStore::from_entries([
            talent_entry(2100, 0, [53_182, 53_183, 0, 0, 0, 0, 0, 0, 0]),
            talent_entry(2101, 53_184, [0; 9]),
        ]);

        assert_eq!(
            resolve_pet_talent_spell_like_cpp(&store, 2100, 0),
            Some((1, 53_182))
        );
        assert_eq!(
            resolve_pet_talent_spell_like_cpp(&store, 2100, 1),
            Some((2, 53_183))
        );
        assert_eq!(resolve_pet_talent_spell_like_cpp(&store, 2100, 2), None);
        assert_eq!(resolve_pet_talent_spell_like_cpp(&store, 2100, 99), None);
        assert_eq!(
            resolve_pet_talent_spell_like_cpp(&store, 2101, 0),
            Some((1, 53_184))
        );
        assert_eq!(resolve_pet_talent_spell_like_cpp(&store, 9999, 0), None);
    }

    #[test]
    fn warden_boundary_toggle_and_snapshot_track_per_account_state() {
        let acct = 88_542_610;
        assert!(!warden_boundary_snapshot_like_cpp(acct).active);
        set_warden_boundary_active_like_cpp(acct, true);
        assert!(warden_boundary_snapshot_like_cpp(acct).active);
        set_warden_boundary_active_like_cpp(acct, false);
        assert!(!warden_boundary_snapshot_like_cpp(acct).active);
    }
}
