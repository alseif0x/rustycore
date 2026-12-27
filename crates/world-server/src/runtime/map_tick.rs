// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical map tick orchestration.
//!
//! C++ `MapManager::Update` (`Maps/MapManager.cpp:287-318`) advances one shared
//! timer, decides `CanUnload` before updating, joins the map updates and then
//! runs `DelayedUpdate`. #787 splits that sequence where C++ drives each map's
//! world sessions (`Maps/Map.cpp:669-680`), so the coordinator can release
//! every synchronous guard for the session phase and resume the same tick.
//!
//! Separated from `runtime/map.rs` under #787, following that file's recorded
//! split direction: canonical tick orchestration apart from respawn
//! persistence projections and recipient delivery.

use super::map::{
    build_loaded_grid_creature_respawn_record_like_cpp,
    build_loaded_grid_gameobject_respawn_record_like_cpp,
};
use super::tick_summary::{
    CanonicalMapObjectValuesUpdateLikeCpp, CanonicalObjectVisibilityDestroyLikeCpp,
    CanonicalSpawnGroupConditionTickSummaryLikeCpp,
};
use super::*;

/// One admitted map of a split canonical tick and the sessions C++ would drive
/// inside its `Map::Update` (#787).
#[derive(Debug)]
pub(crate) struct CanonicalMapSessionPassPlanLikeCpp {
    pub(crate) plan: wow_map::MapTickPlanLikeCpp,
    /// Per admitted map, its in-world players in `m_mapRefManager` order.
    pub(crate) participants: Vec<CanonicalMapSessionPassMapLikeCpp>,
    /// Reusable ids retired by this tick. Their chest-source generations must
    /// commit before the map manager releases them to a new map.
    pub(crate) instance_ids_to_retire: Vec<wow_map::MapTickParticipantLikeCpp>,
}

/// One admitted map and the sessions its tick drives, with the identities
/// frozen under the guard that is released immediately afterwards (#787).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalMapSessionPassMapLikeCpp {
    pub(crate) key: wow_map::MapKey,
    /// The incarnation of the map this tick admitted; a map recreated under the
    /// same key during the pass is a different map.
    pub(crate) incarnation: u64,
    pub(crate) participants: Vec<wow_map::MapSessionPassParticipantLikeCpp>,
}

/// The owned result of the admitted synchronous respawn prelude. The next
/// producer step can inspect the plan and queued DB intents before consuming
/// this value in the continuation.
pub(crate) struct CanonicalMapRecoveryPrelude {
    plan: wow_map::MapTickPlanLikeCpp,
    summary: CanonicalSpawnGroupConditionTickSummaryLikeCpp,
}

impl CanonicalMapRecoveryPrelude {
    /// The admitted map set used to prepare and resume this tick.
    pub(crate) fn plan(&self) -> &wow_map::MapTickPlanLikeCpp {
        &self.plan
    }

    /// Respawn DB intents and counts produced by the synchronous prelude.
    #[cfg(test)]
    pub(crate) fn summary(&self) -> &CanonicalSpawnGroupConditionTickSummaryLikeCpp {
        &self.summary
    }

    /// Mutable access for submitting this prelude's DB intents exactly once
    /// while the existing respawn-order gate is held.
    pub(crate) fn summary_mut(&mut self) -> &mut CanonicalSpawnGroupConditionTickSummaryLikeCpp {
        &mut self.summary
    }

    /// Return the one owned plan when the producer must abandon this tick.
    pub(crate) fn into_plan(self) -> wow_map::MapTickPlanLikeCpp {
        self.plan
    }
}

/// Freeze the Player set the admitted object-update visits will reach after
/// respawns have run. Both map identity and Player residence are rechecked
/// under the manager guard before the caller releases it for phase delivery.
pub(crate) fn player_recovery_pass_maps(
    manager: &wow_map::MapManager,
    prelude: &CanonicalMapRecoveryPrelude,
) -> Vec<CanonicalMapSessionPassMapLikeCpp> {
    let diff_ms = prelude.plan.effective_diff_ms();
    prelude
        .plan
        .updated_maps_like_cpp()
        .iter()
        .filter_map(|admitted| {
            if manager.map_incarnation_like_cpp(admitted.key) != Some(admitted.incarnation) {
                return None;
            }
            let map = manager.find_map(admitted.key.map_id, admitted.key.instance_id)?;
            let visited = map
                .map()
                .object_update_visit_plan_for_current_tick(diff_ms)
                .player_update_guids
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>();
            let participants = manager
                .map_session_pass_participants_like_cpp(admitted.key)
                .into_iter()
                .filter(|participant| visited.contains(&participant.guid))
                .collect();
            Some(CanonicalMapSessionPassMapLikeCpp {
                key: admitted.key,
                incarnation: admitted.incarnation,
                participants,
            })
        })
        .collect()
}

/// A process-unique identity for one canonical map coordinator.
///
/// Two coordinators would produce the same epoch sequence, so the epoch alone
/// cannot tell a session whose request it is holding. C++ has one
/// `MapManager::Update` caller and needs no such identity.
pub(crate) fn canonical_map_coordinator_id_like_cpp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// C++ `MapManager::Update` up to the point where each map drives its world
/// sessions. The caller must release every synchronous guard before delivering
/// the session requests, and then resume the same tick with
/// [`canonical_map_tick_resume_like_cpp`].
pub(crate) fn canonical_map_tick_begin_like_cpp(
    manager: &mut wow_map::MapManager,
    diff_ms: u32,
) -> Option<CanonicalMapSessionPassPlanLikeCpp> {
    let plan = manager.begin_tick_like_cpp(diff_ms).into_started()?;
    let instance_ids_to_retire = manager.take_pending_instance_id_retirements_like_cpp();
    let participants = plan
        .updated_maps_like_cpp()
        .iter()
        .map(|participant| CanonicalMapSessionPassMapLikeCpp {
            key: participant.key,
            incarnation: participant.incarnation,
            participants: manager.map_session_pass_participants_like_cpp(participant.key),
        })
        .collect();
    Some(CanonicalMapSessionPassPlanLikeCpp {
        plan,
        participants,
        instance_ids_to_retire,
    })
}

/// The rest of the same canonical tick, resumed with the diff saved at the
/// split. Runs exactly once per plan.
#[cfg(test)]
pub(crate) fn canonical_map_tick_resume_like_cpp(
    manager: &mut wow_map::MapManager,
    plan: wow_map::MapTickPlanLikeCpp,
    scheduler: &mut CanonicalRespawnConditionSchedulerLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    condition_store: &wow_data::ConditionEntriesByTypeStore,
    map_store: &wow_data::MapStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<CanonicalSpawnGroupConditionTickSummaryLikeCpp> {
    canonical_map_tick_resume_with_creature_owner_like_cpp(
        manager,
        plan,
        scheduler,
        canonical_spawn_metadata,
        condition_store,
        map_store,
        loaded_grid_creature_respawn_caches,
        None,
    )
}

/// The creature phase of one admitted tick, run on the locked canonical manager.
pub(crate) type CanonicalMapCreaturePhaseLikeCpp<'a> =
    &'a mut dyn FnMut(&mut wow_map::MapManager, &wow_map::MapTickPlanLikeCpp);

/// [`canonical_map_tick_resume_like_cpp`] with the canonical creature runtime
/// (#1263 F6-8D3b-1; since F6-8E the only creature runtime). The creature phase runs
/// after the respawn phase and before the object visitors, where C++
/// `Map::Update` runs `ProcessRespawns` and then `Creature::Update`
/// (`Maps/Map.cpp:682-735`), on the coordinator state the admission fence
/// checks. The visitors keep `ExternalRuntime`: the executor is that external
/// owner, so the canonical map's own partial creature visitor never ticks a
/// creature a second time.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(crate) fn canonical_map_tick_resume_with_creature_owner_like_cpp(
    manager: &mut wow_map::MapManager,
    plan: wow_map::MapTickPlanLikeCpp,
    scheduler: &mut CanonicalRespawnConditionSchedulerLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    condition_store: &wow_data::ConditionEntriesByTypeStore,
    map_store: &wow_data::MapStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    creature_phase: Option<CanonicalMapCreaturePhaseLikeCpp<'_>>,
) -> Option<CanonicalSpawnGroupConditionTickSummaryLikeCpp> {
    let prelude = prepare_map_recovery_prelude(
        manager,
        plan,
        scheduler,
        canonical_spawn_metadata,
        condition_store,
        map_store,
        loaded_grid_creature_respawn_caches,
    )?;
    continue_map_recovery_prelude(
        manager,
        prelude,
        canonical_spawn_metadata,
        map_store,
        loaded_grid_creature_respawn_caches,
        creature_phase,
    )
}

/// Run the existing respawn prelude while the manager still owns the same
/// admitted tick. Invalid epochs are rejected before any respawn effects.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_map_recovery_prelude(
    manager: &mut wow_map::MapManager,
    plan: wow_map::MapTickPlanLikeCpp,
    scheduler: &mut CanonicalRespawnConditionSchedulerLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    condition_store: &wow_data::ConditionEntriesByTypeStore,
    map_store: &wow_data::MapStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<CanonicalMapRecoveryPrelude> {
    let effective_diff_ms = plan.effective_diff_ms();
    if manager.tick_coordination_like_cpp()
        != wow_map::MapTickCoordinationStateLikeCpp::AwaitingSessions(plan.epoch_like_cpp())
    {
        // Respawn work is part of the same admitted tick. Refuse it before
        // touching any map when the coordinator no longer owns that plan.
        return None;
    }
    // TrinityCore runs ProcessRespawns and UpdateSpawnGroupConditions after
    // the map's session pass and before ObjectUpdater (`Map.cpp:682-693`).
    // Keep that phase inside the admitted map incarnations, before the resume
    // method visits objects and captures SendObjectUpdates values.
    let summary = canonical_map_tick_respawn_phase_like_cpp(
        manager,
        plan.updated_maps_like_cpp(),
        effective_diff_ms,
        scheduler,
        canonical_spawn_metadata,
        condition_store,
        map_store,
        loaded_grid_creature_respawn_caches,
    );
    Some(CanonicalMapRecoveryPrelude { plan, summary })
}

/// Continue the same owned tick after its prelude. The manager's existing
/// resume operation validates admitted map incarnations and runs the tick tail
/// only when that plan successfully resumes.
pub(crate) fn continue_map_recovery_prelude(
    manager: &mut wow_map::MapManager,
    prelude: CanonicalMapRecoveryPrelude,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    map_store: &wow_data::MapStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    creature_phase: Option<CanonicalMapCreaturePhaseLikeCpp<'_>>,
) -> Option<CanonicalSpawnGroupConditionTickSummaryLikeCpp> {
    if manager.tick_coordination_like_cpp()
        != wow_map::MapTickCoordinationStateLikeCpp::AwaitingSessions(prelude.plan.epoch_like_cpp())
    {
        return None;
    }

    if let Some(creature_phase) = creature_phase {
        creature_phase(manager, &prelude.plan);
    }
    // The canonical map still carries an intentionally incomplete Creature
    // visitor. Production behaviour is owned by the legacy/session runtime;
    // declare that owner so this tick cannot mutate and discard a shadow plan.
    let resumed = manager
        .resume_tick_with_pool_update_loaded_grid_records_context_owner_and_selection_like_cpp(
            prelude.plan,
            canonical_spawn_metadata.spawn_store(),
            canonical_spawn_metadata.pool_mgr_like_cpp(),
            |map, object_type, spawn_id| match object_type {
                wow_map::SpawnObjectType::Creature => {
                    build_loaded_grid_creature_respawn_record_like_cpp(
                        map,
                        object_type,
                        spawn_id,
                        canonical_spawn_metadata,
                        loaded_grid_creature_respawn_caches,
                    )
                }
                wow_map::SpawnObjectType::GameObject => {
                    build_loaded_grid_gameobject_respawn_record_like_cpp(
                        map,
                        object_type,
                        spawn_id,
                        canonical_spawn_metadata,
                        loaded_grid_creature_respawn_caches,
                    )
                }
                wow_map::SpawnObjectType::AreaTrigger => None,
            },
            wow_map::MapCreatureUpdateOwnerLikeCpp::ExternalRuntime,
            wow_map::MapObjectUpdateSelectionLikeCpp::NearbyCells,
        );
    if resumed != wow_map::MapTickResumeLikeCpp::Resumed {
        // Earlier respawn and Creature phases may already have
        // mutated map state. Do not run or report the remaining tick tail.
        return None;
    }
    canonical_map_tick_tail_like_cpp(manager, prelude.summary, map_store)
}

#[cfg(test)]
pub(crate) fn canonical_map_update_tick_set_inactive_like_cpp(
    manager: &mut wow_map::MapManager,
    diff_ms: u32,
    scheduler: &mut CanonicalRespawnConditionSchedulerLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    condition_store: &wow_data::ConditionEntriesByTypeStore,
    map_store: &wow_data::MapStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<CanonicalSpawnGroupConditionTickSummaryLikeCpp> {
    let plan = canonical_map_tick_begin_like_cpp(manager, diff_ms)?;
    canonical_map_tick_resume_like_cpp(
        manager,
        plan.plan,
        scheduler,
        canonical_spawn_metadata,
        condition_store,
        map_store,
        loaded_grid_creature_respawn_caches,
    )
}

/// Execute the respawn and spawn-group condition phase for the maps admitted
/// by one split tick.
///
/// TrinityCore places this phase before `resetMarkedCells` and the
/// `ObjectUpdater` visitors (`Map.cpp:682-693`).  The plan's incarnation list
/// is the authority here: sessions run while the manager guard is released,
/// so a map recreated under the same key must not receive the predecessor's
/// respawn work.
#[allow(clippy::too_many_arguments)]
fn canonical_map_tick_respawn_phase_like_cpp(
    manager: &mut wow_map::MapManager,
    admitted_maps: &[wow_map::MapTickParticipantLikeCpp],
    effective_diff_ms: u32,
    scheduler: &mut CanonicalRespawnConditionSchedulerLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    condition_store: &wow_data::ConditionEntriesByTypeStore,
    map_store: &wow_data::MapStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> CanonicalSpawnGroupConditionTickSummaryLikeCpp {
    let mut summary = CanonicalSpawnGroupConditionTickSummaryLikeCpp::default();
    if !scheduler.update(effective_diff_ms) {
        return summary;
    }

    // C++ `Map::Update` calls `ProcessRespawns()` immediately before
    // `UpdateSpawnGroupConditions()` when `_respawnCheckTimer` expires.  The
    // represented in-memory branches and their asynchronous DB statements
    // remain unchanged; only their position in the tick moves before the
    // object visitors.
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        });
    manager.for_admitted_maps_mut_like_cpp(admitted_maps, |managed_map| {
        summary.maps_evaluated += 1;
        let map_kind = managed_map.kind();
        let map_id = managed_map.map_id();
        let instance_id = managed_map.instance_id();
        let map_is_instanceable = map_store
            .get(map_id)
            .is_some_and(|entry| entry.is_instanceable_like_cpp());
        let before_respawn_keys = managed_map
            .map()
            .respawn_timer_keys_like_cpp()
            .collect::<BTreeSet<_>>();
        let respawn_summary = managed_map
            .map_mut()
            .process_due_respawns_composite_loaded_grid_respawns_like_cpp(
                now_secs,
                canonical_spawn_metadata.spawn_store(),
                canonical_spawn_metadata.linked_respawns_like_cpp(),
                canonical_spawn_metadata.pool_mgr_like_cpp(),
                wow_map::linked_respawn_jitter_secs_like_cpp(),
                false,
                |_, _| false,
                wow_map::pool_explicit_roll_like_cpp,
                wow_map::pool_choose_equal_indices_like_cpp,
                true,
                |map, object_type, spawn_id| match object_type {
                    wow_map::SpawnObjectType::Creature => {
                        build_loaded_grid_creature_respawn_record_like_cpp(
                            map,
                            object_type,
                            spawn_id,
                            canonical_spawn_metadata,
                            loaded_grid_creature_respawn_caches,
                        )
                    }
                    wow_map::SpawnObjectType::GameObject => {
                        build_loaded_grid_gameobject_respawn_record_like_cpp(
                            map,
                            object_type,
                            spawn_id,
                            canonical_spawn_metadata,
                            loaded_grid_creature_respawn_caches,
                        )
                    }
                    wow_map::SpawnObjectType::AreaTrigger => None,
                },
            );
        summary.respawn_deleted_inactive_spawn_group +=
            respawn_summary.deleted_inactive_spawn_group;
        summary.respawn_deleted_live_object_blocker += respawn_summary.deleted_live_object_blocker;
        for rescheduled in respawn_summary.rescheduled_linked_respawns {
            match queue_respawn_db_save_like_cpp(
                map_kind,
                map_is_instanceable,
                map_id,
                instance_id,
                rescheduled,
            ) {
                RespawnDbSaveQueueOutcomeLikeCpp::Queued(save) => {
                    summary.respawn_db_save_queued += 1;
                    summary.respawn_db_saves.push(save);
                }
                RespawnDbSaveQueueOutcomeLikeCpp::SkippedNonWorldMap => {
                    summary.respawn_db_save_skipped_non_world_map += 1;
                }
                RespawnDbSaveQueueOutcomeLikeCpp::SkippedInstanceableMap => {
                    summary.respawn_db_save_skipped_instanceable_map += 1;
                }
                RespawnDbSaveQueueOutcomeLikeCpp::SkippedInvalidMapId => {
                    summary.respawn_db_save_skipped_invalid_map_id += 1;
                }
            }
        }
        summary.respawn_processed_pool_timers += respawn_summary.processed_pool_timers;
        summary.respawn_processed_unloaded_grid_respawns +=
            respawn_summary.processed_unloaded_grid_respawns;
        summary.respawn_executed_loaded_grid_respawns +=
            respawn_summary.executed_loaded_grid_respawns;
        initialize_loaded_grid_primary_records_default_motion_like_cpp(
            managed_map.map_mut(),
            canonical_spawn_metadata.waypoint_paths_like_cpp(),
            &respawn_summary.loaded_grid_primary_records,
        );
        summary.respawn_blocked_loaded_grid_respawn_loads +=
            respawn_summary.blocked_loaded_grid_respawn_loads;
        summary.respawn_blocked_loaded_grid_respawn_add_to_map +=
            respawn_summary.blocked_loaded_grid_respawn_add_to_map;
        summary.respawn_pool_update_plans += respawn_summary.pool_update_plans.len();
        summary.respawn_blocked_pool_plan_errors += respawn_summary.blocked_pool_plan_errors.len();
        summary.respawn_blocked_missing_spawn_data += respawn_summary.blocked_missing_spawn_data;
        summary.respawn_blocked_pool_runtime += respawn_summary.blocked_pool_runtime;
        summary.respawn_blocked_do_respawn_runtime += respawn_summary.blocked_do_respawn_runtime;
        summary.respawn_blocked_linked_respawn_non_future +=
            respawn_summary.blocked_linked_respawn_non_future;
        summary.respawn_blocked_unsupported_spawn_type +=
            respawn_summary.blocked_unsupported_spawn_type;

        let outcomes = apply_canonical_spawn_group_condition_update_loaded_grid_records_like_cpp(
            managed_map,
            canonical_spawn_metadata,
            condition_store,
            loaded_grid_creature_respawn_caches,
        );
        summary.outcomes += outcomes.len();
        summary.applied_set_inactive += outcomes
            .iter()
            .filter(|outcome| outcome.applied_change.is_some())
            .count();
        summary.planned_spawn += outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome.action,
                    wow_map::map::SpawnGroupConditionActionLikeCpp::Spawn { .. }
                )
            })
            .count();
        summary.planned_despawn += outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome.action,
                    wow_map::map::SpawnGroupConditionActionLikeCpp::Despawn { .. }
                )
            })
            .count();
        for spawn in outcomes
            .iter()
            .filter_map(|outcome| outcome.spawn_outcome.as_ref())
        {
            summary.condition_spawn_executed_loaded_grid_spawns +=
                spawn.executed_loaded_grid_spawns;
            initialize_loaded_grid_primary_records_default_motion_like_cpp(
                managed_map.map_mut(),
                canonical_spawn_metadata.waypoint_paths_like_cpp(),
                &spawn.loaded_grid_primary_records,
            );
            summary.condition_spawn_blocked_loaded_grid_spawn_loads +=
                spawn.blocked_loaded_grid_spawn_loads;
            summary.condition_spawn_blocked_loaded_grid_creature_loads +=
                spawn.blocked_loaded_grid_creature_loads;
            summary.condition_spawn_blocked_loaded_grid_gameobject_loads +=
                spawn.blocked_loaded_grid_gameobject_loads;
            summary.condition_spawn_blocked_loaded_grid_spawn_add_to_map +=
                spawn.blocked_loaded_grid_spawn_add_to_map;
            summary.condition_spawn_load_plan_count += spawn.load_plans.len();
            summary.condition_spawn_unsupported_spawn_types += spawn.unsupported_spawn_types;
            summary.condition_spawn_skipped_respawn_timer_active +=
                spawn.skipped_respawn_timer_active;
            summary.condition_spawn_skipped_live_object_active += spawn.skipped_live_object_active;
            summary.condition_spawn_skipped_unloaded_grid += spawn.skipped_unloaded_grid;
            summary.condition_spawn_skipped_difficulty_mismatch +=
                spawn.skipped_difficulty_mismatch;
        }
        for despawn in outcomes
            .iter()
            .filter_map(|outcome| outcome.despawn_outcome)
        {
            if despawn.blocked_missing_group == 0 && despawn.blocked_system_group == 0 {
                summary.despawn_executed += 1;
            }
            summary.despawn_objects_removed += despawn.objects_removed;
            summary.despawn_respawn_timers_removed += despawn.respawn_timers_removed;
            summary.despawn_blocked_missing_group += despawn.blocked_missing_group;
            summary.despawn_blocked_system_group += despawn.blocked_system_group;
            summary.despawn_unsupported_live_types += despawn.unsupported_live_despawn_types;
            summary.despawn_respawn_timer_unsupported_types +=
                despawn.respawn_timer_unsupported_types;
            summary.despawn_stale_index_entries += despawn.stale_index_entries;
            summary.despawn_remove_errors += despawn.remove_errors;
        }
        let after_respawn_keys = managed_map
            .map()
            .respawn_timer_keys_like_cpp()
            .collect::<BTreeSet<_>>();
        for &(object_type, spawn_id) in before_respawn_keys.difference(&after_respawn_keys) {
            match queue_respawn_db_delete_like_cpp(
                map_kind,
                map_is_instanceable,
                map_id,
                instance_id,
                object_type,
                spawn_id,
            ) {
                RespawnDbDeleteQueueOutcomeLikeCpp::Queued(delete) => {
                    summary.respawn_db_delete_queued += 1;
                    summary.respawn_db_deletes.push(delete);
                }
                RespawnDbDeleteQueueOutcomeLikeCpp::SkippedNonWorldMap => {
                    summary.respawn_db_delete_skipped_non_world_map += 1;
                }
                RespawnDbDeleteQueueOutcomeLikeCpp::SkippedInstanceableMap => {
                    summary.respawn_db_delete_skipped_instanceable_map += 1;
                }
                RespawnDbDeleteQueueOutcomeLikeCpp::SkippedInvalidMapId => {
                    summary.respawn_db_delete_skipped_invalid_map_id += 1;
                }
            }
        }
    });

    summary
}

fn canonical_map_tick_tail_like_cpp(
    manager: &mut wow_map::MapManager,
    mut summary: CanonicalSpawnGroupConditionTickSummaryLikeCpp,
    map_store: &wow_data::MapStore,
) -> Option<CanonicalSpawnGroupConditionTickSummaryLikeCpp> {
    summary.player_visibility_refresh_intents =
        manager.take_player_visibility_refresh_intents_like_cpp();
    let map_incarnations = {
        let mut incarnations = std::collections::HashMap::new();
        manager.do_for_all_maps(|managed_map| {
            let key = wow_map::MapKey::new(managed_map.map_id(), managed_map.instance_id());
            if let Some(incarnation) = manager.map_incarnation_like_cpp(key) {
                incarnations.insert(key, incarnation);
            }
        });
        incarnations
    };
    manager.do_for_all_maps_mut(|managed_map| {
        let map_id = managed_map.map_id();
        let instance_id = managed_map.instance_id();
        let map_incarnation = map_incarnations
            .get(&wow_map::MapKey::new(map_id, instance_id))
            .copied()
            .unwrap_or_default();
        summary.object_visibility_destroys.extend(
            managed_map
                .map_mut()
                .take_object_visibility_destroy_recipients_like_cpp()
                .into_iter()
                .map(|intent| CanonicalObjectVisibilityDestroyLikeCpp {
                    map_id,
                    instance_id,
                    map_incarnation,
                    object_guid: intent.object_guid,
                    recipient_guids: intent.recipient_guids,
                }),
        );
        append_map_object_values_updates_like_cpp(&mut summary, managed_map);
        collect_relocation_combat(&mut summary, managed_map);
        if let Ok(map_id) = u16::try_from(map_id) {
            summary.chest_money_restocks.extend(
                managed_map
                    .map_mut()
                    .take_chest_money_restocks()
                    .into_iter()
                    .map(|r| {
                        (
                            wow_persistence::RespawnPersistenceMutationLikeCpp::ArmChestMoney {
                                key: wow_persistence::RespawnPersistenceKeyLikeCpp {
                                    object_type_raw: wow_map::SpawnObjectType::GameObject as u16,
                                    spawn_id: r.spawn_id,
                                    map_id,
                                    instance_id,
                                },
                                realm_id: r.realm_id,
                                generation: r.generation,
                                deadline: r.deadline,
                                persist_respawn: r.persist_respawn,
                            },
                            r.acknowledged,
                        )
                    }),
            );
        }
        summary.expired_pvp_combat_refs.extend(
            managed_map
                .last_expired_pvp_combat_refs_like_cpp()
                .iter()
                .map(|(owner, target)| {
                    (
                        managed_map.map_id(),
                        managed_map.instance_id(),
                        *owner,
                        *target,
                    )
                }),
        );
        let map_kind = managed_map.kind();
        let map_id = managed_map.map_id();
        let instance_id = managed_map.instance_id();
        let map_is_instanceable = map_store
            .get(map_id)
            .is_some_and(|entry| entry.is_instanceable_like_cpp());
        for info in managed_map
            .last_game_objects_update_summary()
            .respawn_db_saves
        {
            match queue_respawn_db_save_like_cpp(
                map_kind,
                map_is_instanceable,
                map_id,
                instance_id,
                info,
            ) {
                RespawnDbSaveQueueOutcomeLikeCpp::Queued(save) => {
                    summary.respawn_db_save_queued += 1;
                    summary.respawn_db_saves.push(save);
                }
                RespawnDbSaveQueueOutcomeLikeCpp::SkippedNonWorldMap => {
                    summary.respawn_db_save_skipped_non_world_map += 1;
                }
                RespawnDbSaveQueueOutcomeLikeCpp::SkippedInstanceableMap => {
                    summary.respawn_db_save_skipped_instanceable_map += 1;
                }
                RespawnDbSaveQueueOutcomeLikeCpp::SkippedInvalidMapId => {
                    summary.respawn_db_save_skipped_invalid_map_id += 1;
                }
            }
        }
    });
    let has_work = !summary.respawn_db_saves.is_empty()
        || !summary.relocation_combat.events.is_empty()
        || !summary.relocation_exits.is_empty()
        || !summary.chest_money_restocks.is_empty()
        || !summary.expired_pvp_combat_refs.is_empty()
        || !summary.player_visibility_refresh_intents.is_empty()
        || !summary.object_values_updates.is_empty()
        || !summary.object_visibility_destroys.is_empty()
        || !summary.respawn_db_deletes.is_empty()
        || summary.maps_evaluated > 0;
    has_work.then_some(summary)
}

fn collect_relocation_combat(
    summary: &mut CanonicalSpawnGroupConditionTickSummaryLikeCpp,
    map: &mut wow_map::ManagedMap,
) {
    use wow_packet::{ServerPacket, packets::combat::SAttackStop};
    use wow_world::runtime_plan::{RecipientRule, RuntimeEvent};
    let Ok(map_id) = u16::try_from(map.map_id()) else {
        return;
    };
    let instance_id = map.instance_id();
    let combat = map.map_mut().take_relocation_combat();
    summary
        .relocation_combat
        .events
        .extend(combat.stops.into_iter().map(|stop| {
            RuntimeEvent {
                source_guid: stop.attacker,
                recipients: RecipientRule::NearbyVisibleDurable {
                    source_guid: stop.attacker,
                    map_id,
                    instance_id,
                    source_position: stop.position,
                    range: stop.range,
                    required_3d: false,
                },
                packet_bytes: SAttackStop {
                    attacker: stop.attacker,
                    victim: stop.victim,
                    now_dead: stop.victim_dead,
                }
                .to_bytes(),
            }
        }));
    summary
        .relocation_exits
        .extend(
            combat
                .player_exits
                .into_iter()
                .map(|(attacker_guid, victim_guid)| {
                    wow_world::session::mailbox::CreatureAttackStopLikeCppCommand {
                        attacker_guid,
                        victim_guid,
                        map_id,
                        instance_id,
                    }
                }),
        );
}

/// Convert the typed snapshots captured by `Map::SendObjectUpdates` while the
/// map guard was held into owned packet bytes. The caller delivers the result
/// only after releasing every synchronous map/persistence guard.
fn append_map_object_values_updates_like_cpp(
    summary: &mut CanonicalSpawnGroupConditionTickSummaryLikeCpp,
    managed_map: &wow_map::ManagedMap,
) {
    let Ok(map_id) = u16::try_from(managed_map.map_id()) else {
        return;
    };
    let instance_id = managed_map.instance_id();
    let updates = managed_map.last_send_object_updates_summary_like_cpp();

    // Player/Unit snapshots have viewer-dependent field visibility and are
    // consumed exclusively by the Session-side P3.10 adapter.  Routing their
    // unfiltered bytes through this generic rail would duplicate delivery and
    // expose owner-only Player fields to observers.  Keep the generic rail for
    // object families whose packet is viewer-independent until each earns its
    // own typed consumer.

    for update in updates.game_object_values_updates {
        let Some(packet) =
            wow_world::entity_update_bridge::game_object_values_update_to_update_object(
                update.guid,
                map_id,
                &update.values_update,
            )
        else {
            continue;
        };
        summary
            .object_values_updates
            .push(CanonicalMapObjectValuesUpdateLikeCpp {
                map_id,
                instance_id,
                object_guid: update.guid,
                packet_bytes: packet.to_bytes(),
                unit_values_update: None,
            });
    }

    for update in updates.corpse_values_updates {
        let Some(packet) = wow_world::entity_update_bridge::corpse_values_update_to_update_object(
            update.guid,
            map_id,
            &update.values_update,
        ) else {
            continue;
        };
        summary
            .object_values_updates
            .push(CanonicalMapObjectValuesUpdateLikeCpp {
                map_id,
                instance_id,
                object_guid: update.guid,
                packet_bytes: packet.to_bytes(),
                unit_values_update: None,
            });
    }

    for update in updates.area_trigger_values_updates {
        let Some(packet) =
            wow_world::entity_update_bridge::area_trigger_values_update_to_update_object(
                update.guid,
                map_id,
                &update.values_update,
            )
        else {
            continue;
        };
        summary
            .object_values_updates
            .push(CanonicalMapObjectValuesUpdateLikeCpp {
                map_id,
                instance_id,
                object_guid: update.guid,
                packet_bytes: packet.to_bytes(),
                unit_values_update: None,
            });
    }

    for update in updates.scene_object_values_updates {
        let Some(packet) =
            wow_world::entity_update_bridge::scene_object_values_update_to_update_object(
                update.guid,
                map_id,
                &update.values_update,
            )
        else {
            continue;
        };
        summary
            .object_values_updates
            .push(CanonicalMapObjectValuesUpdateLikeCpp {
                map_id,
                instance_id,
                object_guid: update.guid,
                packet_bytes: packet.to_bytes(),
                unit_values_update: None,
            });
    }

    for update in updates.conversation_values_updates {
        let Some(packet) =
            wow_world::entity_update_bridge::conversation_values_update_to_update_object(
                update.guid,
                map_id,
                &update.values_update,
            )
        else {
            continue;
        };
        summary
            .object_values_updates
            .push(CanonicalMapObjectValuesUpdateLikeCpp {
                map_id,
                instance_id,
                object_guid: update.guid,
                packet_bytes: packet.to_bytes(),
                unit_values_update: None,
            });
    }
}

#[cfg(test)]
#[path = "map_tick_tests.rs"]
mod tests;
