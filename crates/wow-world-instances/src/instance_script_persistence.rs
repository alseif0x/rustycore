// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.54 `InstanceScript` <-> `InstanceLockPersistencePortLikeCpp` durable
//! save/hydrate bridge (`InstanceScript::SaveToDB` / `InstanceSaveMgr::LoadInstances`,
//! `instance` table, L15 / L24 / #48).

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use wow_data::DungeonEncounterStore;
use wow_persistence::{
    CharacterInstanceLockPersistenceRowLikeCpp, InstanceLockPersistenceLoadOutcomeLikeCpp,
    InstanceLockPersistenceMutationLikeCpp, InstanceLockPersistenceOutcomeLikeCpp,
    InstanceLockPersistencePlanLikeCpp, InstanceLockPersistencePortLikeCpp,
    SharedInstanceLockPersistenceRowLikeCpp,
};

use crate::instance_blueprints::create_wotlk_instance_script_like_cpp;
use crate::instance_script::{
    INSTANCE_SCRIPT_REGISTRY, InstanceScriptStateLikeCpp, instance_script_register_like_cpp,
};

const MAX_PENDING_INSTANCE_LOCK_PLANS_LIKE_CPP: usize = 512;

static PENDING_INSTANCE_LOCK_PERSISTENCE_PLANS: LazyLock<
    Mutex<VecDeque<InstanceLockPersistencePlanLikeCpp>>,
> = LazyLock::new(|| Mutex::new(VecDeque::new()));

/// Enqueue a boss-kill `InstanceLockPersistencePlanLikeCpp` (`character_instance_lock` +
/// `instance` mutations) for async DB commit outside every lock.
pub fn push_pending_instance_lock_persistence_plan_like_cpp(
    plan: InstanceLockPersistencePlanLikeCpp,
) {
    if plan.is_empty() {
        return;
    }
    if let Ok(mut guard) = PENDING_INSTANCE_LOCK_PERSISTENCE_PLANS.lock() {
        if guard.len() >= MAX_PENDING_INSTANCE_LOCK_PLANS_LIKE_CPP {
            let _ = guard.pop_front();
        }
        guard.push_back(plan);
    }
}

/// Drain every queued boss-kill `InstanceLockPersistencePlanLikeCpp` in FIFO order.
#[must_use]
pub fn drain_pending_instance_lock_persistence_plans_like_cpp()
-> Vec<InstanceLockPersistencePlanLikeCpp> {
    PENDING_INSTANCE_LOCK_PERSISTENCE_PLANS
        .lock()
        .ok()
        .map(|mut guard| guard.drain(..).collect())
        .unwrap_or_default()
}

/// Build the atomic delete-before-insert persistence plan for one canonical `InstanceScript`
/// using `DungeonEncounter.db2` `Bit` values (`1u32 << encounter.bit`).
#[must_use]
pub fn build_instance_script_save_plan_with_store_like_cpp(
    script: &InstanceScriptStateLikeCpp,
    difficulty_id: u8,
    encounter_store: &DungeonEncounterStore,
    entrance_world_safe_loc_id: u32,
) -> InstanceLockPersistencePlanLikeCpp {
    let mut plan = InstanceLockPersistencePlanLikeCpp::default();
    plan.push(
        InstanceLockPersistenceMutationLikeCpp::DeleteSharedInstance {
            instance_id: script.instance_id,
        },
    );
    plan.push(
        InstanceLockPersistenceMutationLikeCpp::InsertSharedInstance {
            instance_id: script.instance_id,
            data: script.serialize_save_data_like_cpp(),
            completed_encounters_mask: script
                .completed_encounters_mask_with_store_like_cpp(difficulty_id, encounter_store),
            entrance_world_safe_loc_id,
        },
    );
    plan
}

/// Build the atomic delete-before-insert persistence plan for one canonical `InstanceScript`
/// (`CHAR_DEL_INSTANCE` + `CHAR_INS_INSTANCE`, matching `InstanceScript::SaveToDB`).
#[must_use]
pub fn build_instance_script_save_plan_like_cpp(
    script: &InstanceScriptStateLikeCpp,
    entrance_world_safe_loc_id: u32,
) -> InstanceLockPersistencePlanLikeCpp {
    let mut plan = InstanceLockPersistencePlanLikeCpp::default();
    plan.push(
        InstanceLockPersistenceMutationLikeCpp::DeleteSharedInstance {
            instance_id: script.instance_id,
        },
    );
    plan.push(
        InstanceLockPersistenceMutationLikeCpp::InsertSharedInstance {
            instance_id: script.instance_id,
            data: script.serialize_save_data_like_cpp(),
            completed_encounters_mask: script.completed_encounters_mask_like_cpp(),
            entrance_world_safe_loc_id,
        },
    );
    plan
}

/// Snapshot the registered `InstanceScript` for `(map_id, instance_id)` under a short sync
/// lock, release the lock, and commit `instance.data` + `completedEncountersMask` via
/// `InstanceLockPersistencePortLikeCpp`.
pub async fn persist_instance_script_state_like_cpp(
    map_id: u16,
    instance_id: u32,
    entrance_world_safe_loc_id: u32,
    port: &dyn InstanceLockPersistencePortLikeCpp,
) -> Option<InstanceLockPersistenceOutcomeLikeCpp> {
    let plan = {
        let reg = INSTANCE_SCRIPT_REGISTRY.lock().ok()?;
        let script = reg.get(&(map_id, instance_id))?;
        build_instance_script_save_plan_like_cpp(script, entrance_world_safe_loc_id)
    };
    Some(port.commit_plan_like_cpp(plan).await)
}

/// Synchronously instantiate and register every matching WotLK `InstanceScript` blueprint from
/// already-loaded shared `instance` and `character_instance_lock` rows (no `.await` / no extra DB
/// query; used by `world-server` startup right alongside `InstanceLockMgr::Load`).
///
/// `map_id_by_instance` supplies any known `instance_id -> map_id` mapping in addition to
/// mappings discovered from `character_rows`.
#[must_use]
pub fn hydrate_instance_scripts_from_rows_like_cpp(
    shared_rows: &[SharedInstanceLockPersistenceRowLikeCpp],
    character_rows: &[CharacterInstanceLockPersistenceRowLikeCpp],
    map_id_by_instance: &HashMap<u32, u16>,
) -> usize {
    let mut resolved_maps = map_id_by_instance.clone();
    for char_row in character_rows {
        if let Ok(map_u16) = u16::try_from(char_row.map_id) {
            resolved_maps.entry(char_row.instance_id).or_insert(map_u16);
        }
    }

    let mut hydrated = 0usize;
    for row in shared_rows {
        let Some(&map_id) = resolved_maps.get(&row.instance_id) else {
            continue;
        };
        let Some(mut script) = create_wotlk_instance_script_like_cpp(map_id, row.instance_id)
        else {
            continue;
        };
        if !row.data.is_empty() && script.load_save_data_like_cpp(&row.data) {
            instance_script_register_like_cpp(script);
            hydrated += 1;
        }
    }
    hydrated
}

/// Load shared `instance` rows from `InstanceLockPersistencePortLikeCpp` (ZERO lock held
/// across `.await`), instantiate each matching WotLK `InstanceScript` blueprint, restore
/// saved boss states via `load_save_data_like_cpp`, and register it into
/// `INSTANCE_SCRIPT_REGISTRY`.
///
/// `map_id_by_instance` supplies any known `instance_id -> map_id` mapping in addition to
/// mappings discovered from `character_instance_lock` rows returned in the same snapshot.
pub async fn hydrate_instance_scripts_from_port_like_cpp(
    port: &dyn InstanceLockPersistencePortLikeCpp,
    map_id_by_instance: &HashMap<u32, u16>,
) -> Result<usize, String> {
    let (shared_rows, character_rows) = match port.load_all_like_cpp().await {
        InstanceLockPersistenceLoadOutcomeLikeCpp::Loaded {
            shared_rows,
            character_rows,
        } => (shared_rows, character_rows),
        InstanceLockPersistenceLoadOutcomeLikeCpp::Failed { reason } => return Err(reason),
    };
    Ok(hydrate_instance_scripts_from_rows_like_cpp(
        &shared_rows,
        &character_rows,
        map_id_by_instance,
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use wow_persistence::PersistenceFutureLikeCpp;

    use super::*;
    use crate::instance_blueprints::{
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, instance_script_register_for_map_like_cpp,
    };
    use crate::instance_script::{
        EncounterStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_completed_encounters_mask_like_cpp,
        instance_script_set_boss_state_like_cpp,
    };

    struct InMemoryInstancePort {
        shared: Mutex<HashMap<u32, SharedInstanceLockPersistenceRowLikeCpp>>,
    }

    impl InstanceLockPersistencePortLikeCpp for InMemoryInstancePort {
        fn load_all_like_cpp<'a>(
            &'a self,
        ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceLoadOutcomeLikeCpp> {
            let shared_rows = self.shared.lock().unwrap().values().cloned().collect();
            Box::pin(async move {
                InstanceLockPersistenceLoadOutcomeLikeCpp::Loaded {
                    shared_rows,
                    character_rows: Vec::new(),
                }
            })
        }

        fn commit_plan_like_cpp<'a>(
            &'a self,
            plan: InstanceLockPersistencePlanLikeCpp,
        ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceOutcomeLikeCpp> {
            let mut guard = self.shared.lock().unwrap();
            for m in plan.mutations {
                match m {
                    InstanceLockPersistenceMutationLikeCpp::DeleteSharedInstance {
                        instance_id,
                    } => {
                        guard.remove(&instance_id);
                    }
                    InstanceLockPersistenceMutationLikeCpp::InsertSharedInstance {
                        instance_id,
                        data,
                        completed_encounters_mask,
                        entrance_world_safe_loc_id,
                    } => {
                        guard.insert(
                            instance_id,
                            SharedInstanceLockPersistenceRowLikeCpp {
                                instance_id,
                                data,
                                completed_encounters_mask,
                                entrance_world_safe_loc_id,
                            },
                        );
                    }
                    _ => {}
                }
            }
            Box::pin(async { InstanceLockPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn icc_instance_script_persists_and_survives_full_restart_hydration() {
        let map_id = INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP;
        let instance_id = 63_199;
        instance_script_clear_like_cpp(map_id, instance_id);
        assert!(instance_script_register_for_map_like_cpp(
            map_id,
            instance_id
        ));

        // Defeat Lord Marrowgar (boss 0) and Deathbringer Saurfang (boss 3); leave Putricide InProgress.
        let _ = instance_script_set_boss_state_like_cpp(
            map_id,
            instance_id,
            0,
            EncounterStateLikeCpp::Done,
        )
        .unwrap();
        let _ = instance_script_set_boss_state_like_cpp(
            map_id,
            instance_id,
            3,
            EncounterStateLikeCpp::Done,
        )
        .unwrap();
        let _ = instance_script_set_boss_state_like_cpp(
            map_id,
            instance_id,
            6,
            EncounterStateLikeCpp::InProgress,
        )
        .unwrap();
        let mask_before = instance_script_completed_encounters_mask_like_cpp(map_id, instance_id);
        assert_eq!(mask_before, (1 << 0) | (1 << 3));

        // Persist to port, wipe in-memory registry (simulating server restart), then hydrate!
        let port = InMemoryInstancePort {
            shared: Mutex::new(HashMap::new()),
        };
        let outcome = persist_instance_script_state_like_cpp(map_id, instance_id, 1700, &port)
            .await
            .unwrap();
        assert_eq!(outcome, InstanceLockPersistenceOutcomeLikeCpp::Committed);

        instance_script_clear_like_cpp(map_id, instance_id);
        assert_eq!(
            instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
            0
        );

        let hydrated = hydrate_instance_scripts_from_port_like_cpp(
            &port,
            &HashMap::from([(instance_id, map_id)]),
        )
        .await
        .unwrap();
        assert_eq!(hydrated, 1);
        assert_eq!(
            instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
            mask_before
        );
        instance_script_clear_like_cpp(map_id, instance_id);
    }
}
