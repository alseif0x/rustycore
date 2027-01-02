// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-nesting door synchronization (`InstanceScript::AddDoor` / `UpdateDoorState`)
//! and `DungeonEncounter.db2` bit-mask synchronization helpers split from
//! `instance_script.rs`.

use wow_core::ObjectGuid;
use wow_data::DungeonEncounterStore;
use wow_entities::GoState;
use wow_map::Map;

use crate::instance_script::{
    EncounterStateLikeCpp, INSTANCE_SCRIPT_REGISTRY, InstanceScriptStateLikeCpp,
    SetBossStateOutcomeLikeCpp,
};

impl InstanceScriptStateLikeCpp {
    /// Synchronize each boss's `dungeon_encounter_bit` from `DungeonEncounterStore` for
    /// `difficulty_id` (`InstanceScript::LoadDungeonEncounterData`, `Map.cpp:3074`).
    pub fn sync_encounter_bits_from_store_like_cpp(
        &mut self,
        difficulty_id: u8,
        encounter_store: &DungeonEncounterStore,
    ) {
        for boss in &mut self.bosses {
            let entry = boss
                .dungeon_encounter_ids
                .iter()
                .copied()
                .filter(|&id| id != 0)
                .find_map(|id| {
                    encounter_store.get(id).filter(|e| {
                        e.difficulty_id == 0 || e.difficulty_id == i32::from(difficulty_id)
                    })
                })
                .or_else(|| {
                    boss.dungeon_encounter_ids
                        .iter()
                        .copied()
                        .filter(|&id| id != 0)
                        .find_map(|id| encounter_store.get(id))
                })
                .or_else(|| {
                    boss.dungeon_encounter_id
                        .filter(|&id| id != 0)
                        .and_then(|id| encounter_store.get(id))
                });
            if let Some(encounter) = entry {
                boss.dungeon_encounter_bit = Some(
                    u8::try_from(encounter.bit)
                        .ok()
                        .filter(|&bit| bit < 32)
                        .unwrap_or(u8::MAX),
                );
            }
        }
    }

    /// Bitmask of completed encounters using `1u32 << encounter.bit` from `DungeonEncounter.db2`
    /// (`Map.cpp:3074`, `InstanceLockMgr.cpp:353`), falling back to bound `dungeon_encounter_bit`
    /// or `1u32 << idx` only when the boss has no matching `DungeonEncounterStore` entry.
    #[must_use]
    pub fn completed_encounters_mask_with_store_like_cpp(
        &self,
        difficulty_id: u8,
        encounter_store: &DungeonEncounterStore,
    ) -> u32 {
        let mut mask = 0u32;
        for (idx, boss) in self.bosses.iter().enumerate() {
            if boss.state != EncounterStateLikeCpp::Done {
                continue;
            }
            let entry = boss
                .dungeon_encounter_ids
                .iter()
                .copied()
                .filter(|&id| id != 0)
                .find_map(|id| {
                    encounter_store.get(id).filter(|e| {
                        e.difficulty_id == 0 || e.difficulty_id == i32::from(difficulty_id)
                    })
                })
                .or_else(|| {
                    boss.dungeon_encounter_ids
                        .iter()
                        .copied()
                        .filter(|&id| id != 0)
                        .find_map(|id| encounter_store.get(id))
                })
                .or_else(|| {
                    boss.dungeon_encounter_id
                        .filter(|&id| id != 0)
                        .and_then(|id| encounter_store.get(id))
                });
            if let Some(encounter) = entry {
                if let Ok(bit) = u32::try_from(encounter.bit)
                    && bit < 32
                {
                    mask |= 1u32 << bit;
                }
            } else if let Some(bit) = boss.dungeon_encounter_bit {
                if bit < 32 {
                    mask |= 1u32 << u32::from(bit);
                }
            } else if idx < 32 {
                mask |= 1u32 << idx;
            }
        }
        mask
    }
}

/// Synchronize `DungeonEncounter.db2` `Bit` values for `(map_id, instance_id)` from
/// `encounter_store` under one short `INSTANCE_SCRIPT_REGISTRY` lock and return
/// `(serialized_save_data, completed_encounters_mask)` computed with `1u32 << encounter.bit`.
#[must_use]
pub fn instance_script_sync_encounter_bits_like_cpp(
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    encounter_store: &DungeonEncounterStore,
) -> Option<(String, u32)> {
    let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
    let script = reg.get_mut(&(map_id, instance_id))?;
    script.sync_encounter_bits_from_store_like_cpp(difficulty_id, encounter_store);
    let mask = script.completed_encounters_mask_with_store_like_cpp(difficulty_id, encounter_store);
    Some((script.serialize_save_data_like_cpp(), mask))
}

/// Register a spawned door GameObject against a live `InstanceScript` and synchronize
/// its initial `GoState` on `map` (`InstanceScript::AddDoor`).
pub fn instance_script_register_door_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    go_entry: u32,
    go_guid: ObjectGuid,
) -> Option<bool> {
    let initial_open = {
        let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
        let script = reg.get_mut(&(map_id, instance_id))?;
        script.register_door_guid_like_cpp(go_entry, go_guid)?
    };
    let target_state = if initial_open {
        GoState::Active
    } else {
        GoState::Ready
    };
    let _ = map.set_gameobject_go_state_like_cpp(go_guid, target_state);
    Some(initial_open)
}

/// Unregister a despawned door GameObject (`InstanceScript::AddDoor(door, false)`).
pub fn instance_script_unregister_door_like_cpp(
    map_id: u16,
    instance_id: u32,
    go_entry: u32,
    go_guid: ObjectGuid,
) {
    if let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock()
        && let Some(script) = reg.get_mut(&(map_id, instance_id))
    {
        script.unregister_door_guid_like_cpp(go_entry, go_guid);
    }
}

/// Non-nesting batch `InstanceScript::AddDoor` registration: registers every spawned
/// `(go_entry, go_guid)` matching `DoorData` on `(map_id, instance_id)` under one short
/// `INSTANCE_SCRIPT_REGISTRY` lock (caller must NOT hold `MapManager`), returning
/// `(go_guid, initial_open)` pairs to apply to `Map` after releasing the registry lock.
#[must_use]
pub fn instance_script_register_doors_batch_like_cpp(
    map_id: u16,
    instance_id: u32,
    spawned_gos: &[(u32, ObjectGuid)],
) -> Vec<(ObjectGuid, bool)> {
    if instance_id == 0 || spawned_gos.is_empty() {
        return Vec::new();
    }
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return Vec::new();
    };
    let Some(script) = reg.get_mut(&(map_id, instance_id)) else {
        return Vec::new();
    };
    let mut updates = Vec::new();
    for &(go_entry, go_guid) in spawned_gos {
        let already_registered = script
            .door_guids
            .get(&go_entry)
            .is_some_and(|guids| guids.contains(&go_guid));
        if already_registered {
            continue;
        }
        if let Some(is_open) = script.register_door_guid_like_cpp(go_entry, go_guid) {
            updates.push((go_guid, is_open));
        }
    }
    updates
}

/// Resolve `(go_entry, is_open)` door transitions from `SetBossStateOutcomeLikeCpp::door_states`
/// into live registered `(go_guid, is_open)` pairs under one short `INSTANCE_SCRIPT_REGISTRY`
/// lock (caller must NOT hold `MapManager`).
#[must_use]
pub fn instance_script_resolve_door_guids_like_cpp(
    map_id: u16,
    instance_id: u32,
    door_states: &[(u32, bool)],
) -> Vec<(ObjectGuid, bool)> {
    if instance_id == 0 || door_states.is_empty() {
        return Vec::new();
    }
    let Ok(reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return Vec::new();
    };
    let Some(script) = reg.get(&(map_id, instance_id)) else {
        return Vec::new();
    };
    let mut updates = Vec::new();
    for &(go_entry, is_open) in door_states {
        if let Some(guids) = script.door_guids.get(&go_entry) {
            for &go_guid in guids {
                updates.push((go_guid, is_open));
            }
        }
    }
    updates
}

/// Scan every spawned GameObject on `map`, register any matching `DoorData` doors into
/// `INSTANCE_SCRIPT_REGISTRY`, and apply their initial `GoState` (`InstanceScript::OnGameObjectCreate`
/// -> `AddDoor` -> `UpdateDoorState`). Returns the number of door GameObjects synchronized.
pub fn instance_script_sync_spawned_doors_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
) -> usize {
    if instance_id == 0 {
        return 0;
    }
    let spawned_gos: Vec<(u32, ObjectGuid)> = map
        .typed_game_object_guids_like_cpp()
        .into_iter()
        .filter_map(|guid| {
            let entry = map.get_typed_game_object(guid)?.world().object().entry();
            (entry != 0).then_some((entry, guid))
        })
        .collect();
    let updates = instance_script_register_doors_batch_like_cpp(map_id, instance_id, &spawned_gos);
    let mut updated = 0usize;
    for (go_guid, is_open) in updates {
        let target_state = if is_open {
            GoState::Active
        } else {
            GoState::Ready
        };
        if map
            .set_gameobject_go_state_like_cpp(go_guid, target_state)
            .new_state
            .is_some()
        {
            updated += 1;
        }
    }
    updated
}

/// Transition a boss on the registered `InstanceScript` and immediately apply all
/// affected `DoorData` GameObject state updates onto `map`.
pub fn instance_script_set_boss_state_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    boss_id: u32,
    state: EncounterStateLikeCpp,
) -> Option<(SetBossStateOutcomeLikeCpp, usize)> {
    let (outcome, guid_updates): (SetBossStateOutcomeLikeCpp, Vec<(ObjectGuid, bool)>) = {
        let mut reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
        let script = reg.get_mut(&(map_id, instance_id))?;
        let outcome = script.set_boss_state_like_cpp(boss_id, state);
        let mut updates = Vec::new();
        for &(go_entry, is_open) in &outcome.door_states {
            if let Some(guids) = script.door_guids.get(&go_entry) {
                for &g in guids {
                    updates.push((g, is_open));
                }
            }
        }
        (outcome, updates)
    };
    let mut updated = 0usize;
    for (go_guid, is_open) in guid_updates {
        let target_state = if is_open {
            GoState::Active
        } else {
            GoState::Ready
        };
        if map
            .set_gameobject_go_state_like_cpp(go_guid, target_state)
            .new_state
            .is_some()
        {
            updated += 1;
        }
    }
    Some((outcome, updated))
}
