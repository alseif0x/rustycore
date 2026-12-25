// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lock-free deferred post-cast signals for `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING`
//! spell effects (`SPELL_EFFECT_GAMEOBJECT_DAMAGE`, `SPELL_EFFECT_GAMEOBJECT_REPAIR`,
//! `SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE`, Wave P2.213 / `#48`).
//!
//! Enqueued under `MapManager` in `wotlk_effects_batch3.rs` and drained strictly
//! outside `MapManager` in `wow-world-application/src/destructible_building_live.rs`
//! to deliver `SMSG_DESTRUCTIBLE_BUILDING_DAMAGE` (`0x26f9`), broadcast `UpdateObject`
//! VALUES updates, queue `sEventScripts` triggers, and invoke BG/WG `DestroyGate`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use wow_core::ObjectGuid;
use wow_entities::{GameObjectDestructibleStateLikeCpp, GameObjectValuesUpdate};

/// One pending destructible building update produced by a player/siege spell hit.
#[derive(Debug, Clone)]
pub struct PendingDestructibleBuildingEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub go_guid: ObjectGuid,
    pub go_entry: u32,
    pub caster_guid: ObjectGuid,
    pub owner_player_guid: ObjectGuid,
    pub spell_id: i32,
    /// Wire `DestructibleBuildingDamage::Damage` (`-change`: positive for damage, negative for repair).
    pub wire_damage: i32,
    /// `true` for `ModifyHealth` (`EffectGameObjectDamage`/`Repair`), `false` for `SetDestructionState`.
    pub send_damage_packet: bool,
    pub new_state: GameObjectDestructibleStateLikeCpp,
    pub state_changed: bool,
    pub values_update: GameObjectValuesUpdate,
    pub event_ids_to_trigger: Vec<u32>,
}

static PENDING_DESTRUCTIBLE_EVENTS_LIKE_CPP: OnceLock<
    Mutex<HashMap<ObjectGuid, Vec<PendingDestructibleBuildingEventLikeCpp>>>,
> = OnceLock::new();

fn queue_lock() -> &'static Mutex<HashMap<ObjectGuid, Vec<PendingDestructibleBuildingEventLikeCpp>>> {
    PENDING_DESTRUCTIBLE_EVENTS_LIKE_CPP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn push_pending_destructible_building_event_like_cpp(
    owner_player_guid: ObjectGuid,
    event: PendingDestructibleBuildingEventLikeCpp,
) {
    if let Ok(mut guard) = queue_lock().lock() {
        guard.entry(owner_player_guid).or_default().push(event);
    }
}

#[must_use]
pub fn take_pending_destructible_building_events_like_cpp(
    owner_player_guid: ObjectGuid,
) -> Vec<PendingDestructibleBuildingEventLikeCpp> {
    queue_lock()
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&owner_player_guid))
        .unwrap_or_default()
}

pub fn clear_pending_destructible_building_events_for_tests_like_cpp() {
    if let Ok(mut guard) = queue_lock().lock() {
        guard.clear();
    }
}
