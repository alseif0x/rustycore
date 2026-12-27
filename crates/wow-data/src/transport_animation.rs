// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 `TransportAnimation` & `TransportRotation` animation catalog
//! (`TransportMgr.h:118-130`, `TransportMgr.cpp:251-267, 658-714`, Wave P2.230 / `#48`).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock, RwLock};

use anyhow::Result;

use crate::maps_world::{
    TransportAnimationEntry, TransportAnimationStore, TransportRotationEntry,
    TransportRotationStore,
};

/// C++ `TransportAnimation` (`TransportMgr.h:118-130`): path keyframes and rotations
/// indexed by `TimeIndex` (ms) for one `GAMEOBJECT_TYPE_TRANSPORT` entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransportAnimationInfoLikeCpp {
    pub path: BTreeMap<u32, TransportAnimationEntry>,
    pub rotations: BTreeMap<u32, TransportRotationEntry>,
    pub total_time: u32,
}

impl TransportAnimationInfoLikeCpp {
    /// C++ `TransportMgr::AddPathNodeToTransport` (`TransportMgr.h:168`, `TransportMgr.cpp:251-264`).
    pub fn add_path_node(&mut self, entry: TransportAnimationEntry) {
        if entry.time_index > self.total_time {
            self.total_time = entry.time_index;
        }
        self.path.insert(entry.time_index, entry);
    }

    /// C++ `TransportMgr::AddPathRotationToTransport` (`TransportMgr.h:170`, `TransportMgr.cpp:265-266`).
    pub fn add_rotation_node(&mut self, entry: TransportRotationEntry) {
        self.rotations.insert(entry.time_index, entry);
    }

    /// C++ `TransportAnimation::GetPrevAnimNode` (`TransportMgr.cpp:668-678`):
    /// returns the keyframe strictly before `lower_bound(time)`, wrapping to `rbegin()` when at `begin()`.
    #[must_use]
    pub fn get_prev_anim_node(&self, time: u32) -> Option<&TransportAnimationEntry> {
        if self.path.is_empty() {
            return None;
        }
        if let Some((_, prev)) = self.path.range(..time).next_back() {
            Some(prev)
        } else {
            self.path.values().next_back()
        }
    }

    /// C++ `TransportAnimation::GetNextAnimNode` (`TransportMgr.cpp:692-702`):
    /// returns `lower_bound(time)`, wrapping to `begin()` when at `end()`.
    #[must_use]
    pub fn get_next_anim_node(&self, time: u32) -> Option<&TransportAnimationEntry> {
        if self.path.is_empty() {
            return None;
        }
        if let Some((_, next)) = self.path.range(time..).next() {
            Some(next)
        } else {
            self.path.values().next()
        }
    }

    /// C++ `TransportAnimation::GetPrevAnimRotation` (`TransportMgr.cpp:680-690`).
    #[must_use]
    pub fn get_prev_anim_rotation(&self, time: u32) -> Option<&TransportRotationEntry> {
        if self.rotations.is_empty() {
            return None;
        }
        if let Some((_, prev)) = self.rotations.range(..time).next_back() {
            Some(prev)
        } else {
            self.rotations.values().next_back()
        }
    }

    /// C++ `TransportAnimation::GetNextAnimRotation` (`TransportMgr.cpp:704-714`).
    #[must_use]
    pub fn get_next_anim_rotation(&self, time: u32) -> Option<&TransportRotationEntry> {
        if self.rotations.is_empty() {
            return None;
        }
        if let Some((_, next)) = self.rotations.range(time..).next() {
            Some(next)
        } else {
            self.rotations.values().next()
        }
    }
}

/// Process-wide `sTransportMgr->_transportAnimations` (`TransportAnimation.db2` + `TransportRotation.db2`).
#[derive(Debug, Clone, Default)]
pub struct TransportAnimationCatalogLikeCpp {
    by_entry: HashMap<u32, TransportAnimationInfoLikeCpp>,
}

static GLOBAL_TRANSPORT_ANIM_STORE: OnceLock<
    RwLock<Option<Arc<TransportAnimationCatalogLikeCpp>>>,
> = OnceLock::new();

fn global_slot() -> &'static RwLock<Option<Arc<TransportAnimationCatalogLikeCpp>>> {
    GLOBAL_TRANSPORT_ANIM_STORE.get_or_init(|| RwLock::new(None))
}

impl TransportAnimationCatalogLikeCpp {
    /// Build a catalog from raw `TransportAnimation` and `TransportRotation` rows
    /// (`TransportMgr::LoadTransportAnimationAndRotation`, `TransportMgr.cpp:251-267`).
    #[must_use]
    pub fn from_entries(
        anims: impl IntoIterator<Item = TransportAnimationEntry>,
        rots: impl IntoIterator<Item = TransportRotationEntry>,
    ) -> Self {
        let mut by_entry: HashMap<u32, TransportAnimationInfoLikeCpp> = HashMap::new();
        for anim in anims {
            by_entry
                .entry(anim.transport_id)
                .or_default()
                .add_path_node(anim);
        }
        for rot in rots {
            by_entry
                .entry(rot.game_objects_id)
                .or_default()
                .add_rotation_node(rot);
        }
        Self { by_entry }
    }

    /// Load `TransportAnimation.db2` and `TransportRotation.db2` from `data_dir/dbc/<locale>`.
    pub fn load_from_data_dir(data_dir: &str, locale: &str) -> Result<Self> {
        let anim_store = TransportAnimationStore::load(data_dir, locale)?;
        let rot_store = TransportRotationStore::load(data_dir, locale)?;
        Ok(Self::from_entries(
            anim_store.entries().cloned(),
            rot_store.entries().cloned(),
        ))
    }

    #[must_use]
    pub fn get(&self, transport_entry: u32) -> Option<&TransportAnimationInfoLikeCpp> {
        self.by_entry.get(&transport_entry)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.by_entry.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_entry.is_empty()
    }

    pub fn install_global_live_store_like_cpp(store: Arc<Self>) {
        if let Ok(mut guard) = global_slot().write() {
            *guard = Some(store);
        }
    }

    #[must_use]
    pub fn global_live_store_like_cpp() -> Option<Arc<Self>> {
        global_slot().read().ok()?.as_ref().cloned()
    }

    pub fn clear_global_live_store_like_cpp() {
        if let Ok(mut guard) = global_slot().write() {
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_animation_prev_next_wrap_and_total_time_match_cpp() {
        use crate::maps_world::Db2Position3;
        let cat = TransportAnimationCatalogLikeCpp::from_entries(
            [
                TransportAnimationEntry {
                    id: 1,
                    pos: Db2Position3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    sequence_id: 0,
                    time_index: 0,
                    transport_id: 176080,
                },
                TransportAnimationEntry {
                    id: 2,
                    pos: Db2Position3 {
                        x: 0.0,
                        y: 0.0,
                        z: 10.0,
                    },
                    sequence_id: 0,
                    time_index: 5_000,
                    transport_id: 176080,
                },
                TransportAnimationEntry {
                    id: 3,
                    pos: Db2Position3 {
                        x: 0.0,
                        y: 0.0,
                        z: 20.0,
                    },
                    sequence_id: 0,
                    time_index: 10_000,
                    transport_id: 176080,
                },
            ],
            [
                TransportRotationEntry {
                    id: 10,
                    rot: [0.0, 0.0, 0.0, 1.0],
                    time_index: 0,
                    game_objects_id: 176080,
                },
                TransportRotationEntry {
                    id: 11,
                    rot: [0.0, 0.0, 1.0, 0.0],
                    time_index: 10_000,
                    game_objects_id: 176080,
                },
            ],
        );

        let info = cat.get(176080).unwrap();
        assert_eq!(info.total_time, 10_000);
        // At time 0: lower_bound(0) == begin() -> prev wraps to rbegin (10_000), next == 0
        assert_eq!(info.get_prev_anim_node(0).unwrap().time_index, 10_000);
        assert_eq!(info.get_next_anim_node(0).unwrap().time_index, 0);
        // At time 2_500: prev == 0, next == 5_000
        assert_eq!(info.get_prev_anim_node(2_500).unwrap().time_index, 0);
        assert_eq!(info.get_next_anim_node(2_500).unwrap().time_index, 5_000);
        // At time 12_000 (past end): prev == 10_000, next wraps to begin (0)
        assert_eq!(info.get_prev_anim_node(12_000).unwrap().time_index, 10_000);
        assert_eq!(info.get_next_anim_node(12_000).unwrap().time_index, 0);
        // Rotations
        assert_eq!(info.get_prev_anim_rotation(5_000).unwrap().time_index, 0);
        assert_eq!(
            info.get_next_anim_rotation(5_000).unwrap().time_index,
            10_000
        );
    }
}
