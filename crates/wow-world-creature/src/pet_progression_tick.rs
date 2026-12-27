// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.210 live Pet weapon-damage scaling, corpse/owner-link lifecycle
//! (`Pet::Update`, `Pet.cpp:630-659`), and pet killing-blow creature finalization
//! + Hunter pet XP (`KillRewarder.cpp:166-168`).

use wow_constants::unit::{DeathState, UnitDynFlags};
use wow_core::ObjectGuid;
use wow_entities::{Pet, PetAliveOwnerUpdateOutcome, PetCorpseUpdateOutcome, PetType};
use wow_map::{GridLifecycle, Map, TerrainGridLoader};
use wow_packet::ServerPacket;
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;

use crate::pet_ai_tick::PET_DEFAULT_SWING_MS_LIKE_CPP;

/// Compute canonical pet melee hit damage from `Guardian::InitStatsForLevel`
/// weapon bounds (`ai_ownership().min_damage..=max_damage`) plus attack power
/// (`ap / 14.0 * swing_secs`), replacing the legacy `level * 3` placeholder.
#[must_use]
pub(crate) fn compute_pet_melee_damage_like_cpp(pet: &Pet) -> u32 {
    let creature = pet.creature();
    let ai = creature.ai_ownership();
    let level = u32::try_from(creature.unit().data().level.max(1)).unwrap_or(1);
    let has_initialized_bounds =
        ai.min_damage > 1 || ai.max_damage > 2 || (level <= 1 && ai.min_damage > 0);
    let (min_dmg, max_dmg) = if has_initialized_bounds {
        (
            ai.min_damage.max(1),
            ai.max_damage.max(ai.min_damage.max(1)),
        )
    } else {
        let min = level.saturating_sub(level / 4).max(1);
        let max = level.saturating_add(level / 4).max(min);
        (min, max)
    };
    let avg_weapon = (min_dmg.saturating_add(max_dmg)) / 2;
    let ap = creature.combat_log_stats_like_cpp().attack_power.max(0) as f32;
    let swing_secs = (PET_DEFAULT_SWING_MS_LIKE_CPP as f32) / 1000.0;
    let ap_bonus = ((ap / 14.0) * swing_secs).round().max(0.0) as u32;
    avg_weapon.saturating_add(ap_bonus).max(1)
}

/// Evaluate C++ `Pet::Update` corpse & alive owner-link removal gates
/// (`Pet.cpp:630-659`) without touching any locks outside `map`.
///
/// Returns `true` when the pet must be removed (`PET_SAVE_NOT_IN_SLOT`).
#[must_use]
pub(crate) fn should_remove_pet_for_corpse_or_owner_link_like_cpp<Terrain, Lifecycle>(
    map: &Map<Terrain, Lifecycle>,
    pet_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    now_unix: i64,
) -> bool
where
    Terrain: TerrainGridLoader,
    Lifecycle: GridLifecycle,
{
    let Some(pet) = map.get_typed_pet(pet_guid) else {
        return false;
    };
    let creature = pet.creature();
    if creature.unit().death_state() == DeathState::Corpse {
        return matches!(
            pet.update_corpse_like_cpp(now_unix),
            PetCorpseUpdateOutcome::Remove { .. }
        );
    }
    if !creature.is_alive() {
        return false;
    }

    let pet_pos = creature.position();
    let vis_range = creature.visibility_range_like_cpp().max(90.0);
    let (within_vis, is_possessed, owner_pet_guid) = match map.get_typed_player(owner_guid) {
        Some(owner) => {
            let owner_pos = owner.unit().world().position();
            let control = &owner.unit().subsystems().control;
            let owner_pet = (!control.pet_guid().is_empty()).then_some(control.pet_guid());
            let possessed = control.charmed_guid == Some(pet_guid);
            (
                pet_pos.distance(&owner_pos) <= vis_range,
                possessed,
                owner_pet,
            )
        }
        None => (false, false, None),
    };

    matches!(
        pet.update_alive_owner_link_like_cpp(within_vis, is_possessed, owner_pet_guid),
        PetAliveOwnerUpdateOutcome::RemoveLostOwner { .. }
            | PetAliveOwnerUpdateOutcome::RemoveUnlinkedControlled { .. }
    )
}

/// Finalize a creature killed by a pet's melee swing or autocast spell on `map`:
/// - Transitions the victim creature to `DeathState::Corpse`, sets `LOOTABLE`
///   dynamic flag, and taps it to `owner_guid`.
/// - Awards Hunter pet XP (`KillRewarder.cpp:166-168`) and rescales pet damage/HP
///   on pet level-up.
/// - Returns serialized `UpdateObject` VALUES bytes for the slain creature (and
///   optionally for the pet if XP/level changed).
pub(crate) fn finalize_pet_killing_blow_like_cpp<Terrain, Lifecycle>(
    map: &mut Map<Terrain, Lifecycle>,
    map_id: u16,
    pet_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    now_unix: i64,
) -> (Option<Vec<u8>>, Option<Vec<u8>>)
where
    Terrain: TerrainGridLoader,
    Lifecycle: GridLifecycle,
{
    let mut victim_level = 1u8;
    let mut victim_can_give_xp = false;
    let mut victim_update_bytes = None;

    let _ = map.with_creature_mut_like_cpp(victim_guid, |target| {
        victim_level = target.level().max(1);
        victim_can_give_xp = target.can_give_experience_like_cpp();
        target.combat_stop();
        target.set_tapped_by_player(owner_guid, &[owner_guid]);
        target.set_death_state_runtime(DeathState::Corpse, now_unix);
        target
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_dynamic_flag(UnitDynFlags::Lootable as u32);
        let update = target.unit().values_update();
        victim_update_bytes =
            unit_values_update_to_update_object(victim_guid, map_id, &update).map(|p| p.to_bytes());
    });

    let owner_level = map
        .get_typed_player(owner_guid)
        .map_or(1, |p| p.unit().data().level.max(1) as u8);

    let mut pet_update_bytes = None;
    if victim_can_give_xp
        && let Some(pet) = map.get_typed_pet_mut(pet_guid)
        && pet.pet_type() == PetType::Hunter
        && pet.creature().is_alive()
    {
        // Standard WotLK baseline kill XP when player & pet are on-level (`45 + 5 * level`).
        let base_xp = 45u32.saturating_add(u32::from(victim_level).saturating_mul(5));
        let outcome = pet.give_pet_xp_like_cpp(base_xp, 80, owner_level, |lvl| {
            u32::from(lvl.max(1)).saturating_mul(400)
        });
        if outcome.accepted {
            if outcome.levels_gained > 0 {
                let new_lvl = u32::from(pet.creature().level().max(1));
                let creature = pet.creature_mut();
                creature.ai_ownership_mut().min_damage = new_lvl.saturating_sub(new_lvl / 4).max(1);
                creature.ai_ownership_mut().max_damage = new_lvl.saturating_add(new_lvl / 4).max(1);
                let new_hp = creature.max_health().max(u64::from(30 + 60 * new_lvl));
                creature.unit_mut().set_max_health(new_hp);
                creature.unit_mut().set_health(new_hp);
            }
            let upd = pet.creature().unit().values_update();
            pet_update_bytes =
                unit_values_update_to_update_object(pet_guid, map_id, &upd).map(|p| p.to_bytes());
        }
    }

    (victim_update_bytes, pet_update_bytes)
}
