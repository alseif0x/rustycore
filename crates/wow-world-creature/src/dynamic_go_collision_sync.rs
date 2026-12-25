// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `GameObject` -> `DynamicMapTree` collision synchronization (`P2.221`).
//!
//! C++ 3.4.3 anchors:
//! - `GameObject::AddToWorld` (`GameObject.cpp:912-921`)
//! - `GameObject::RemoveFromWorld` (`GameObject.cpp:935-937`)
//! - `GameObject::SetGoState` (`GameObject.cpp:3781-3792`)
//! - `GameObject::SetLootState` (`GameObject.cpp:3697-3708`)
//! - `GameObject::SetDestructibleState` (`GameObject.cpp:3604, 3656, 3677`)
//! - `Map::Update` -> `_dynamicTree.update(t_diff)` (`Map.cpp:668`)

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_entities::{
    GAMEOBJECT_TYPE_CHEST, GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING, GAMEOBJECT_TYPE_DOOR,
    GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT, GAMEOBJECT_TYPE_TRANSPORT, GO_FLAG_DESTROYED_LIKE_CPP,
    GameObject, GoState, LootState,
};
use wow_map::DynamicGameObjectSnapshotLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::terrain::LiveTerrainHeights;

/// Summary returned by [`sync_canonical_gameobjects_to_dynamic_tree_like_cpp`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DynamicTreeSyncSummaryLikeCpp {
    pub maps_ticked: usize,
    pub synced_models: usize,
    pub pruned_models: usize,
}

/// Derive exact C++ collision enablement for a canonical `GameObject`
/// (`GameObject.cpp:912, 3604, 3656, 3677, 3697-3708, 3781-3792`).
#[must_use]
pub fn gameobject_collision_enabled_like_cpp(go: &GameObject) -> bool {
    let data = go.data();
    let go_type = data.type_id as u32;
    let is_ready = data.state == GoState::Ready as i8;
    if go_type == u32::from(GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT)
        || go_type == u32::from(GAMEOBJECT_TYPE_TRANSPORT)
    {
        return (data.flags & GO_FLAG_DESTROYED_LIKE_CPP) == 0;
    }
    if go_type == u32::from(GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING) {
        return (data.flags & GO_FLAG_DESTROYED_LIKE_CPP) == 0;
    }
    if go_type == u32::from(GAMEOBJECT_TYPE_DOOR) {
        return is_ready;
    }
    if go_type == u32::from(GAMEOBJECT_TYPE_CHEST) {
        let state = go.loot_state();
        return state == LootState::Ready
            || (!is_ready && matches!(state, LootState::Activated | LootState::JustDeactivated));
    }
    is_ready
}

/// Build a lightweight collision snapshot mirroring `GameObjectModelOwnerImpl`
/// (`GameObject.cpp:4363-4380`) so `DynamicMapTree` updates run strictly outside
/// `MapManager` locks.
#[must_use]
pub fn snapshot_gameobject_for_dynamic_tree_like_cpp(
    go: &GameObject,
) -> DynamicGameObjectSnapshotLikeCpp {
    DynamicGameObjectSnapshotLikeCpp {
        guid: go.world().guid(),
        display_id: go.data().display_id as u32,
        name_set_id: 0,
        position: go.world().position(),
        rotation: go.local_rotation_like_cpp(),
        scale: go.world().object().scale(),
        spawned: go.is_spawned_like_cpp(),
        collision_enabled: gameobject_collision_enabled_like_cpp(go),
        phase_shift: go.world().phase_shift().clone(),
    }
}

/// Synchronize all canonical `Map` `GameObject`s into `terrain`'s per-instance
/// `DynamicMapTree`s and advance each map's `200ms` tree balance timer.
///
/// Lock order: acquires `MapManager` briefly to snapshot canonical `GameObject`s,
/// releases `MapManager`, then updates `LiveTerrainHeights` with zero nested locks.
pub fn sync_canonical_gameobjects_to_dynamic_tree_like_cpp(
    manager: &SharedCanonicalMapManager,
    terrain: &LiveTerrainHeights,
    diff_ms: u32,
) -> DynamicTreeSyncSummaryLikeCpp {
    let map_snapshots: Vec<(u32, u32, Vec<DynamicGameObjectSnapshotLikeCpp>)> = {
        let Ok(guard) = manager.lock() else {
            return DynamicTreeSyncSummaryLikeCpp::default();
        };
        let mut out = Vec::new();
        guard.do_for_all_maps(|managed| {
            let map = managed.map();
            let guids = map.typed_game_object_guids_like_cpp();
            let mut snapshots = Vec::with_capacity(guids.len());
            for guid in guids {
                if let Some(go) = map.get_typed_game_object(guid)
                    && go.data().display_id > 0
                {
                    snapshots.push(snapshot_gameobject_for_dynamic_tree_like_cpp(go));
                }
            }
            out.push((managed.map_id(), managed.instance_id(), snapshots));
        });
        out
    };

    let mut summary = DynamicTreeSyncSummaryLikeCpp::default();
    for (map_id, instance_id, snapshots) in map_snapshots {
        summary.maps_ticked += 1;
        let mut live_guids: HashSet<ObjectGuid> = HashSet::with_capacity(snapshots.len());
        for snapshot in &snapshots {
            live_guids.insert(snapshot.guid);
            if terrain.sync_dynamic_gameobject_like_cpp(map_id, instance_id, snapshot) {
                summary.synced_models += 1;
            }
        }
        summary.pruned_models +=
            terrain.retain_dynamic_gameobjects_like_cpp(map_id, instance_id, &live_guids);
        if diff_ms > 0 {
            terrain.update_dynamic_tree_like_cpp(map_id, instance_id, diff_ms);
        }
    }
    summary
}
