// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use tracing::warn;
use wow_core::ObjectGuid;
use wow_packet::packets::misc::CageBattlePet;

use crate::session::{
    BATTLE_PET_BREED_QUALITY_RARE_LIKE_CPP, BATTLE_PET_CAGE_ITEM_ID_LIKE_CPP,
    MAX_BATTLE_PET_LEVEL_LIKE_CPP, RepresentedAuraEffectLikeCpp,
    RepresentedBattlePetCageItemLikeCpp, RepresentedBattlePetCageOutcomeLikeCpp,
    RepresentedBattlePetDataLikeCpp, RepresentedBattlePetGrantExperienceOutcomeLikeCpp,
    RepresentedBattlePetGrantLevelOutcomeLikeCpp, RepresentedBattlePetLevelCriteriaLikeCpp,
    RepresentedBattlePetQualityOutcomeLikeCpp, RepresentedBattlePetSaveInfoLikeCpp,
    RepresentedBattlePetXpSourceLikeCpp, WorldSession,
};

pub(crate) fn bp_max_pet_level(session: &WorldSession) -> Option<u16> {
    wow_world_inventory::battle_pet_max_pet_level_like_cpp(session)
}

pub(crate) fn bp_count(session: &WorldSession, species: u32, owner_guid: Option<ObjectGuid>) -> u8 {
    wow_world_inventory::battle_pet_count_like_cpp(
        &session.lifecycle,
        &session.fixtures,
        species,
        owner_guid,
    )
}

pub(crate) async fn bp_handle_cage_represented(
    session: &mut WorldSession,
    mut pkt: wow_packet::WorldPacket,
) {
    let request = match CageBattlePet::read_like_cpp(&mut pkt) {
        Ok(request) => request,
        Err(error) => {
            warn!(
                account = session.core.account_id,
                "CageBattlePet parse failed: {error}"
            );
            return;
        }
    };

    let _ = bp_cage_represented(session, request.pet_guid, true, true);
}

pub(crate) fn bp_cage_represented(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    inventory_can_store: bool,
    item_stored: bool,
) -> RepresentedBattlePetCageOutcomeLikeCpp {
    if !session.has_represented_battle_pet_journal_lock_like_cpp() {
        return RepresentedBattlePetCageOutcomeLikeCpp::NoJournalLock;
    }

    let Some(pet) = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get(&pet_guid)
        .cloned()
    else {
        return RepresentedBattlePetCageOutcomeLikeCpp::UnknownPet;
    };

    if wow_world_inventory::battle_pet_species_has_flag_like_cpp(
        session,
        pet.species,
        wow_data::BATTLE_PET_SPECIES_FLAG_NOT_TRADABLE_LIKE_CPP,
    ) {
        return RepresentedBattlePetCageOutcomeLikeCpp::NotTradable;
    }

    if session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pet_slots_like_cpp
        .iter()
        .any(|slot| slot.pet_guid == Some(pet_guid))
    {
        return RepresentedBattlePetCageOutcomeLikeCpp::InBattleSlot;
    }

    if pet.health < pet.max_health {
        return RepresentedBattlePetCageOutcomeLikeCpp::Damaged;
    }

    if !inventory_can_store {
        return RepresentedBattlePetCageOutcomeLikeCpp::InventoryUnavailable;
    }

    if !item_stored {
        return RepresentedBattlePetCageOutcomeLikeCpp::StoreFailed;
    }

    let cage_item = RepresentedBattlePetCageItemLikeCpp {
        item_id: BATTLE_PET_CAGE_ITEM_ID_LIKE_CPP,
        species_id: pet.species,
        breed_data: u32::from(pet.breed) | (u32::from(pet.quality) << 24),
        level: pet.level,
        display_id: pet.display_id,
    };
    session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pet_cage_items_like_cpp
        .push(cage_item);

    let _ = bp_remove_pet(session, pet_guid);
    session.send_packet(&wow_packet::packets::misc::BattlePetDeleted { pet_guid });

    if crate::session::hub_ref(session).represented_summoned_battle_pet_guid_like_cpp()
        == Some(pet_guid)
    {
        let _cleared = session.core.mutate_canonical_player_like_cpp(|player| {
            player.clear_battle_pet_data_like_cpp();
        });
        if _cleared.is_none() {
            session
                .fixtures
                .pets
                .battle_pet_test_fixture_like_cpp
                .represented_summoned_battle_pet_guid_like_cpp = None;
        }
    }

    RepresentedBattlePetCageOutcomeLikeCpp::Caged(cage_item)
}

pub(crate) fn bp_add_represented(
    session: &mut WorldSession,
    species: u32,
    display_id: u32,
    breed: u16,
    quality: u8,
    level: u16,
) -> Option<ObjectGuid> {
    let species_entry = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .battle_pet_species_store
        .as_ref()
        .and_then(|store| store.get(species))
        .cloned()?;

    if !species_entry.has_flag_like_cpp(wow_data::BATTLE_PET_SPECIES_FLAG_WELL_KNOWN_LIKE_CPP) {
        return None;
    }

    let calculated_stats = wow_world_inventory::battle_pet_calculate_stats_like_cpp(
        session, breed, species, quality, level,
    );
    let pet_guid = crate::session::next_represented_battle_pet_guid_like_cpp();
    let owner_info = if species_entry
        .has_flag_like_cpp(wow_data::BATTLE_PET_SPECIES_FLAG_NOT_ACCOUNT_WIDE_LIKE_CPP)
    {
        session.player_guid().map(
            |guid| wow_packet::packets::misc::BattlePetJournalPetOwnerInfo {
                guid,
                player_virtual_realm: 1,
                player_native_realm: 1,
            },
        )
    } else {
        None
    };

    let mut pet = RepresentedBattlePetDataLikeCpp {
        species,
        creature_id: u32::try_from(species_entry.creature_id).unwrap_or_default(),
        display_id,
        breed,
        level,
        exp: 0,
        flags: 0,
        power: 0,
        health: 0,
        max_health: 0,
        speed: 0,
        quality,
        owner_info,
        name: String::new(),
        name_timestamp: 0,
        declined_names: None,
        save_info: RepresentedBattlePetSaveInfoLikeCpp::New,
    };
    crate::session::apply_battle_pet_calculated_stats_like_cpp(&mut pet, calculated_stats);

    session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .insert(pet_guid, pet);
    session.send_battle_pet_updates_like_cpp(&[pet_guid], true);
    session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pet_unique_owned_criteria_like_cpp = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pet_unique_owned_criteria_like_cpp
        .saturating_add(1);
    session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pet_learned_new_pet_criteria_like_cpp
        .push(species);

    Some(pet_guid)
}

pub(crate) fn bp_grant_xp_represented(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    xp: u16,
    xp_source: RepresentedBattlePetXpSourceLikeCpp,
    pet_battle_xp_multiplier: f32,
) -> RepresentedBattlePetGrantExperienceOutcomeLikeCpp {
    if !session.has_represented_battle_pet_journal_lock_like_cpp() {
        return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::NoJournalLock;
    }

    let Some(pet) = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get(&pet_guid)
    else {
        return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::UnknownPet;
    };

    if xp == 0 || xp_source == RepresentedBattlePetXpSourceLikeCpp::Invalid {
        return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::InvalidXpOrSource;
    }

    if wow_world_inventory::battle_pet_species_has_flag_like_cpp(
        session,
        pet.species,
        wow_data::BATTLE_PET_SPECIES_FLAG_CANT_BATTLE_LIKE_CPP,
    ) {
        return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::CantBattle;
    }

    let mut level = pet.level;
    if level >= MAX_BATTLE_PET_LEVEL_LIKE_CPP {
        return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::AlreadyMaxLevel;
    }

    let Some(mut next_level_xp) =
        wow_world_inventory::battle_pet_xp_per_level_like_cpp(session, level)
    else {
        return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::MissingXpRow;
    };

    let species = pet.species;
    let breed = pet.breed;
    let quality = pet.quality;
    let mut total_xp = if xp_source == RepresentedBattlePetXpSourceLikeCpp::PetBattle {
        (f32::from(xp) * pet_battle_xp_multiplier) as u16
    } else {
        xp
    };
    total_xp = total_xp.saturating_add(pet.exp);

    while total_xp >= next_level_xp && level < MAX_BATTLE_PET_LEVEL_LIKE_CPP {
        total_xp = total_xp.saturating_sub(next_level_xp);
        level += 1;

        let Some(row_xp) = wow_world_inventory::battle_pet_xp_per_level_like_cpp(session, level)
        else {
            return RepresentedBattlePetGrantExperienceOutcomeLikeCpp::MissingXpRow;
        };
        next_level_xp = row_xp;

        let criteria = RepresentedBattlePetLevelCriteriaLikeCpp { species, level };
        session
            .fixtures
            .pets
            .battle_pet_test_fixture_like_cpp
            .represented_battle_pet_level_criteria_like_cpp
            .push(criteria);
        if xp_source == RepresentedBattlePetXpSourceLikeCpp::PetBattle {
            session
                .fixtures
                .pets
                .battle_pet_test_fixture_like_cpp
                .represented_battle_pet_active_level_criteria_like_cpp
                .push(criteria);
        }
    }

    let calculated_stats = wow_world_inventory::battle_pet_calculate_stats_like_cpp(
        session, breed, species, quality, level,
    );

    let pet = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get_mut(&pet_guid)
        .expect("pet was checked before XP calculation");
    pet.level = level;
    pet.exp = if level < MAX_BATTLE_PET_LEVEL_LIKE_CPP {
        total_xp
    } else {
        0
    };
    crate::session::apply_battle_pet_calculated_stats_like_cpp(pet, calculated_stats);

    if pet.save_info != RepresentedBattlePetSaveInfoLikeCpp::New {
        pet.save_info = RepresentedBattlePetSaveInfoLikeCpp::Changed;
    }

    session.send_battle_pet_updates_like_cpp(&[pet_guid], false);
    RepresentedBattlePetGrantExperienceOutcomeLikeCpp::Changed
}

pub(crate) fn bp_change_quality_represented(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    quality: u8,
) -> RepresentedBattlePetQualityOutcomeLikeCpp {
    if !session.has_represented_battle_pet_journal_lock_like_cpp() {
        return RepresentedBattlePetQualityOutcomeLikeCpp::NoJournalLock;
    }

    let Some(pet) = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get(&pet_guid)
    else {
        return RepresentedBattlePetQualityOutcomeLikeCpp::UnknownPet;
    };

    if quality > BATTLE_PET_BREED_QUALITY_RARE_LIKE_CPP {
        return RepresentedBattlePetQualityOutcomeLikeCpp::QualityAboveRare;
    }

    if wow_world_inventory::battle_pet_species_has_flag_like_cpp(
        session,
        pet.species,
        wow_data::BATTLE_PET_SPECIES_FLAG_CANT_BATTLE_LIKE_CPP,
    ) {
        return RepresentedBattlePetQualityOutcomeLikeCpp::CantBattle;
    }

    if pet.quality >= quality {
        return RepresentedBattlePetQualityOutcomeLikeCpp::NotUpgrade;
    }

    let breed = pet.breed;
    let species = pet.species;
    let level = pet.level;
    let calculated_stats = wow_world_inventory::battle_pet_calculate_stats_like_cpp(
        session, breed, species, quality, level,
    );

    let pet = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get_mut(&pet_guid)
        .expect("pet was checked before stats calculation");
    pet.quality = quality;
    crate::session::apply_battle_pet_calculated_stats_like_cpp(pet, calculated_stats);

    if pet.save_info != RepresentedBattlePetSaveInfoLikeCpp::New {
        pet.save_info = RepresentedBattlePetSaveInfoLikeCpp::Changed;
    }

    session.send_battle_pet_updates_like_cpp(&[pet_guid], false);
    RepresentedBattlePetQualityOutcomeLikeCpp::Changed
}

pub(crate) fn bp_grant_level_represented(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    granted_levels: u16,
) -> RepresentedBattlePetGrantLevelOutcomeLikeCpp {
    if !session.has_represented_battle_pet_journal_lock_like_cpp() {
        return RepresentedBattlePetGrantLevelOutcomeLikeCpp::NoJournalLock;
    }

    let Some(pet) = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get(&pet_guid)
    else {
        return RepresentedBattlePetGrantLevelOutcomeLikeCpp::UnknownPet;
    };

    if wow_world_inventory::battle_pet_species_has_flag_like_cpp(
        session,
        pet.species,
        wow_data::BATTLE_PET_SPECIES_FLAG_CANT_BATTLE_LIKE_CPP,
    ) {
        return RepresentedBattlePetGrantLevelOutcomeLikeCpp::CantBattle;
    }

    let mut level = pet.level;
    if level >= MAX_BATTLE_PET_LEVEL_LIKE_CPP {
        return RepresentedBattlePetGrantLevelOutcomeLikeCpp::AlreadyMaxLevel;
    }

    if granted_levels == 0 {
        return RepresentedBattlePetGrantLevelOutcomeLikeCpp::NoGrantedLevels;
    }

    let species = pet.species;
    let breed = pet.breed;
    let quality = pet.quality;
    let mut remaining_levels = granted_levels;
    while remaining_levels > 0 && level < MAX_BATTLE_PET_LEVEL_LIKE_CPP {
        level += 1;
        remaining_levels -= 1;
        session
            .fixtures
            .pets
            .battle_pet_test_fixture_like_cpp
            .represented_battle_pet_level_criteria_like_cpp
            .push(RepresentedBattlePetLevelCriteriaLikeCpp { species, level });
    }

    let calculated_stats = wow_world_inventory::battle_pet_calculate_stats_like_cpp(
        session, breed, species, quality, level,
    );

    let pet = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get_mut(&pet_guid)
        .expect("pet was checked before stats calculation");
    pet.level = level;
    if level >= MAX_BATTLE_PET_LEVEL_LIKE_CPP {
        pet.exp = 0;
    }
    crate::session::apply_battle_pet_calculated_stats_like_cpp(pet, calculated_stats);

    if pet.save_info != RepresentedBattlePetSaveInfoLikeCpp::New {
        pet.save_info = RepresentedBattlePetSaveInfoLikeCpp::Changed;
    }

    session.send_battle_pet_updates_like_cpp(&[pet_guid], false);
    RepresentedBattlePetGrantLevelOutcomeLikeCpp::Changed
}

pub(crate) fn bp_remove_pet(session: &mut WorldSession, pet_guid: ObjectGuid) -> bool {
    if !session.has_represented_battle_pet_journal_lock_like_cpp() {
        return false;
    }

    let Some(pet) = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get_mut(&pet_guid)
    else {
        return false;
    };

    pet.save_info = RepresentedBattlePetSaveInfoLikeCpp::Removed;
    true
}

pub(crate) fn bp_modify_name(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    name: String,
    declined_names: Option<wow_packet::packets::misc::DeclinedNamesLikeCpp>,
    timestamp: i64,
) -> bool {
    if !session.has_represented_battle_pet_journal_lock_like_cpp() {
        return false;
    }

    let Some(pet) = session
        .fixtures
        .pets
        .battle_pet_test_fixture_like_cpp
        .represented_battle_pets_like_cpp
        .get_mut(&pet_guid)
    else {
        return false;
    };

    pet.name = name;
    pet.name_timestamp = timestamp;
    pet.declined_names = declined_names;
    if pet.save_info != RepresentedBattlePetSaveInfoLikeCpp::New {
        pet.save_info = RepresentedBattlePetSaveInfoLikeCpp::Changed;
    }
    true
}

pub(crate) fn bp_grant_xp_with_auras(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    xp: u16,
    xp_source: RepresentedBattlePetXpSourceLikeCpp,
) -> RepresentedBattlePetGrantExperienceOutcomeLikeCpp {
    let multiplier = if xp_source == RepresentedBattlePetXpSourceLikeCpp::PetBattle {
        session.total_represented_aura_multiplier_like_cpp(
            RepresentedAuraEffectLikeCpp::ModBattlePetXpPct,
        )
    } else {
        1.0
    };

    bp_grant_xp_represented(session, pet_guid, xp, xp_source, multiplier)
}
