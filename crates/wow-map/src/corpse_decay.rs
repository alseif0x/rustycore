// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `Map::RemoveOldCorpses` corpse-to-bones decay sweep (`Maps/Map.cpp:3804-3828`,
//! `Entities/Corpse/Corpse.cpp:229-239`, `World/World.cpp:2400`) and typed GameObject
//! iteration helper (Wave P2.220 / `#48`).
//!
//! Placed outside `crates/wow-map/src/map/` so the `map/mod.rs` logical hotspot stays flat.

use std::sync::{Mutex, OnceLock};

use wow_core::ObjectGuid;
use wow_entities::{AccessorObjectKind, CorpseType};

use crate::map::{GridLifecycle, Map, TerrainGridLoader};

/// C++ `WUPDATE_CORPSES` interval (`World.cpp:2400`: `20 * MINUTE`).
pub const CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP: i64 = 20 * 60;

static PENDING_CORPSE_DECAY_DIRTY_MAPS_LIKE_CPP: OnceLock<Mutex<Vec<(u16, u32)>>> = OnceLock::new();

fn pending_corpse_decay_dirty_maps_like_cpp() -> &'static Mutex<Vec<(u16, u32)>> {
    PENDING_CORPSE_DECAY_DIRTY_MAPS_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()))
}

/// Queue `(map_id, instance_id)` keys mutated by periodic `Map::RemoveOldCorpses`
/// so the map tick visibility loop refreshes online viewers without coupling
/// `periodic_maintenance` directly to `PlayerRegistry`.
pub fn push_pending_corpse_decay_dirty_maps_like_cpp(maps: &[(u16, u32)]) {
    if maps.is_empty() {
        return;
    }
    if let Ok(mut guard) = pending_corpse_decay_dirty_maps_like_cpp().lock() {
        for &key in maps {
            if !guard.contains(&key) {
                guard.push(key);
            }
        }
    }
}

/// Drain pending corpse-decay dirty `(map_id, instance_id)` keys for visibility refresh.
pub fn take_pending_corpse_decay_dirty_maps_like_cpp() -> Vec<(u16, u32)> {
    pending_corpse_decay_dirty_maps_like_cpp()
        .lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

/// Summary returned by [`Map::remove_old_corpses_like_cpp`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoveOldCorpsesOutcomeLikeCpp {
    /// Owner GUIDs of expired resurrectable corpses (`> 3d`) converted by this pass.
    /// Callers must delete these rows via `MapCorpsePersistencePortLikeCpp::delete_corpse_like_cpp`
    /// strictly outside the `MapManager` lock.
    pub converted_owner_guids: Vec<ObjectGuid>,
    /// Newly spawned `CorpseType::Bones` GUIDs (when `bones_enabled` and grid is loaded).
    pub converted_bones_guids: Vec<ObjectGuid>,
    /// Expired `CorpseType::Bones` GUIDs (`> 60m`) removed from the map.
    pub removed_bones_guids: Vec<ObjectGuid>,
}

impl RemoveOldCorpsesOutcomeLikeCpp {
    pub fn any_changed(&self) -> bool {
        !self.converted_owner_guids.is_empty() || !self.removed_bones_guids.is_empty()
    }
}

impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    /// Deterministic sorted list of all canonical typed `GameObject` GUIDs on this map
    /// (including dormant `respawn_compatibility_mode` records awaiting respawn).
    pub fn typed_game_object_guids_like_cpp(&self) -> Vec<ObjectGuid> {
        let mut guids: Vec<ObjectGuid> = self
            .entity_world
            .iter()
            .filter_map(|(guid, record)| {
                (record.kind() == AccessorObjectKind::GameObject && record.game_object().is_some())
                    .then_some(*guid)
            })
            .collect();
        guids.sort_by_key(ObjectGuid::to_raw_bytes);
        guids
    }

    /// C++ `Map::RemoveOldCorpses` (`Map.cpp:3804-3828`):
    /// 1. Converts every expired resurrectable corpse (`Corpse::IsExpired`, `> 3d`)
    ///    into bones via `convert_corpse_to_bones_like_cpp` (respecting `bones_enabled`
    ///    and `!IsRemovalGrid`).
    /// 2. Removes every expired `CorpseType::Bones` object (`> 60m`) from grid cells
    ///    and `entity_world`.
    ///
    /// DB deletion (`Corpse::DeleteFromDB`) is intentionally deferred to the async
    /// caller (`converted_owner_guids`) so no lock is held across `.await`.
    pub fn remove_old_corpses_like_cpp(
        &mut self,
        now_unix: i64,
        bones_enabled: bool,
    ) -> RemoveOldCorpsesOutcomeLikeCpp {
        let mut outcome = RemoveOldCorpsesOutcomeLikeCpp::default();

        let mut expired_corpse_owners: Vec<ObjectGuid> = self
            .entity_world
            .iter()
            .filter_map(|(_, record)| {
                if record.kind() != AccessorObjectKind::Corpse {
                    return None;
                }
                let corpse = record.corpse()?;
                (corpse.corpse_type() != CorpseType::Bones && corpse.is_expired(now_unix))
                    .then_some(corpse.data().owner)
            })
            .collect();
        expired_corpse_owners.sort_by_key(ObjectGuid::to_raw_bytes);
        expired_corpse_owners.dedup();

        for owner_guid in expired_corpse_owners {
            if let Some(conv) =
                self.convert_corpse_to_bones_like_cpp(owner_guid, bones_enabled, now_unix)
            {
                outcome.converted_owner_guids.push(owner_guid);
                if let Some(bones_guid) = conv.bones_guid {
                    outcome.converted_bones_guids.push(bones_guid);
                }
            }
        }

        let mut expired_bones: Vec<ObjectGuid> = self
            .entity_world
            .iter()
            .filter_map(|(guid, record)| {
                if record.kind() != AccessorObjectKind::Corpse {
                    return None;
                }
                let corpse = record.corpse()?;
                (corpse.corpse_type() == CorpseType::Bones && corpse.is_expired(now_unix))
                    .then_some(*guid)
            })
            .collect();
        expired_bones.sort_by_key(ObjectGuid::to_raw_bytes);

        for bones_guid in expired_bones {
            if self.remove_from_map_like_cpp(bones_guid, true).is_err() {
                let _ = self.remove_map_object(bones_guid);
            }
            outcome.removed_bones_guids.push(bones_guid);
        }

        outcome
    }
}
