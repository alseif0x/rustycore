// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.210 post-cast deferred pet lifecycle signals (`SpellEffects.cpp`,
//! `Pet.cpp`, `Player.cpp:28317-28402`).
//!
//! Enqueued by synchronous spell effect handlers (`SPELL_EFFECT_TAME_CREATURE`,
//! `SPELL_EFFECT_CREATE_TAMED_PET`, `SPELL_EFFECT_SUMMON_PET`, `SPELL_EFFECT_FEED_PET`)
//! and drained strictly outside `MapManager` locks in `wow-world-application` so
//! `character_pet` / `pet_spell` / `item_template_addon` async DB ports and
//! `SMSG_PET_SPELLS_MESSAGE` run cleanly with zero locks held across `.await`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_core::{ObjectGuid, Position};

/// Deferred pet lifecycle work queued during spell effect execution.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingPetLifecycleSignalLikeCpp {
    /// Hunter `Call Pet` (`SPELL_EFFECT_SUMMON_PET` with `entry == 0`, e.g. spell `883`):
    /// load active pet from `PetStable` / `character_pet`, spawn it on the active map,
    /// apply stats/spells, and send `SMSG_PET_SPELLS_MESSAGE`.
    CallHunterPet {
        slot: Option<u8>,
        spawn_pos: Position,
    },
    /// Newly tamed or summoned pet (`Tame Beast`, `Create Tamed Pet`, Warlock `Summon Imp`/`Voidwalker`/etc.):
    /// persist `character_pet` + `pet_spell` via `PetStablePersistencePortLikeCpp`, sync
    /// canonical `Player::PetStable`, and send `SMSG_PET_SPELLS_MESSAGE`.
    PersistAndInitializePet {
        pet_guid: ObjectGuid,
        pet_number: u32,
        entry: u32,
        pet_type: u8,
        created_by_spell: u32,
        slot: u8,
        level: u8,
    },
    /// Hunter `Feed Pet` (`SPELL_EFFECT_FEED_PET`, `101`, `SpellEffects.cpp:3484-3525`):
    /// validate `Pet::HaveInDiet` against `ItemStatsStore` / `item_template_addon.FoodType`
    /// and `CreatureFamily.PetFoodMask`, consume 1 food item + publish `UpdateObject`, and
    /// apply triggered aura `1539` (`Feed Pet Effect`) onto the pet.
    FeedPet {
        pet_guid: ObjectGuid,
        food_item_guid: ObjectGuid,
        food_entry: u32,
        pet_level: i32,
        food_item_level: i32,
        trigger_spell_id: i32,
    },
}

static PENDING_PET_LIFECYCLE_SIGNALS: LazyLock<
    Mutex<HashMap<ObjectGuid, Vec<PendingPetLifecycleSignalLikeCpp>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn push_pending_pet_lifecycle_signal_like_cpp(
    player_guid: ObjectGuid,
    signal: PendingPetLifecycleSignalLikeCpp,
) {
    if let Ok(mut queue) = PENDING_PET_LIFECYCLE_SIGNALS.lock() {
        queue.entry(player_guid).or_default().push(signal);
    }
}

pub fn take_pending_pet_lifecycle_signals_like_cpp(
    player_guid: ObjectGuid,
) -> Vec<PendingPetLifecycleSignalLikeCpp> {
    PENDING_PET_LIFECYCLE_SIGNALS
        .lock()
        .ok()
        .and_then(|mut queue| queue.remove(&player_guid))
        .unwrap_or_default()
}
