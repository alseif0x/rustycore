//! Game-event creature, GameObject, and pool spawn executors (`#1443` S3).

use crate::loaded_grid_records::{
    InitDbPhaseShiftFnLikeCpp, LoadedGridCreatureRespawnCachesLikeCpp,
    build_loaded_grid_creature_spawn_group_spawn_record_like_cpp,
    build_loaded_grid_gameobject_respawn_record_like_cpp,
};
use crate::spawn_store_loader;

pub type InitCreatureDefaultMotionFnLikeCpp =
    fn(&mut wow_entities::Creature, &spawn_store_loader::WaypointPathStoreLikeCpp) -> bool;

pub type InitPrimaryRecordsDefaultMotionFnLikeCpp = fn(
    &mut wow_map::ManagedMapInnerLikeCpp,
    &spawn_store_loader::WaypointPathStoreLikeCpp,
    &[wow_entities::MapObjectRecord],
) -> usize;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GameEventObjectSpawnBucketSummaryLikeCpp {
    pub guids_seen: usize,
    pub missing_spawn_metadata: usize,
    pub represented_object_mgr_grid_additions: usize,
    pub maps_matched: usize,
    pub without_loaded_canonical_maps: usize,
    pub respawn_timers_removed: usize,
    pub respawn_timers_missing: usize,
    pub unloaded_grid_skips: usize,
    pub load_attempts: usize,
    pub loader_blocked_or_missing: usize,
    pub successful_loaded_grid_spawns: usize,
    pub add_to_map_failures: usize,
    pub gameobject_not_spawned_by_default_skips: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameEventCreatureGameObjectSpawnSummaryLikeCpp {
    pub event_id: i16,
    pub missing_event_creature_guids: bool,
    pub missing_event_gameobject_guids: bool,
    pub creature: GameEventObjectSpawnBucketSummaryLikeCpp,
    pub gameobject: GameEventObjectSpawnBucketSummaryLikeCpp,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct GameEventSpawnForEventSummaryLikeCpp {
    pub event_id: i16,
    pub non_pool: GameEventCreatureGameObjectSpawnSummaryLikeCpp,
    pub pool_skipped_due_to_non_pool_bucket: bool,
    pub pool: GameEventPoolEventSpawnSummaryLikeCpp,
}

pub fn game_event_spawn_object_guid_list_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &mut spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    object_type: wow_map::SpawnObjectType,
    spawn_ids: &[wow_map::SpawnId],
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
    init_creature_motion: InitCreatureDefaultMotionFnLikeCpp,
) -> GameEventObjectSpawnBucketSummaryLikeCpp {
    let mut summary = GameEventObjectSpawnBucketSummaryLikeCpp::default();

    for &spawn_id in spawn_ids {
        summary.guids_seen += 1;
        let Some(spawn_data) = canonical_spawn_metadata
            .spawn_store()
            .spawn_data(object_type, spawn_id)
            .cloned()
        else {
            summary.missing_spawn_metadata += 1;
            continue;
        };

        // GameEventMgr::GameEventSpawn indexes the spawn before visiting loaded maps.
        canonical_spawn_metadata.index_game_event_spawn_like_cpp(
            &spawn_data,
            &loaded_grid_creature_respawn_caches.phase_stores.phases,
        );
        summary.represented_object_mgr_grid_additions += 1;

        let mut maps_matched_for_spawn = 0usize;
        manager.do_for_all_maps_mut(|managed_map| {
            if managed_map.map_id() != spawn_data.map_id {
                return;
            }
            maps_matched_for_spawn += 1;
            let map = managed_map.map_mut();
            if map
                .remove_respawn_time_like_cpp(object_type, spawn_id)
                .is_some()
            {
                summary.respawn_timers_removed += 1;
            } else {
                summary.respawn_timers_missing += 1;
            }

            let cell = wow_map::cell_from_world(spawn_data.spawn_point.x, spawn_data.spawn_point.y);
            let grid = wow_map::GridCoord::new(cell.grid_x(), cell.grid_y());
            if !map.is_grid_loaded(grid) {
                summary.unloaded_grid_skips += 1;
                return;
            }

            summary.load_attempts += 1;
            let Some(records) = (match object_type {
                wow_map::SpawnObjectType::Creature => {
                    build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(
                        map,
                        object_type,
                        spawn_id,
                        canonical_spawn_metadata,
                        loaded_grid_creature_respawn_caches,
                        init_phase_shift,
                    )
                }
                wow_map::SpawnObjectType::GameObject => {
                    build_loaded_grid_gameobject_respawn_record_like_cpp(
                        map,
                        object_type,
                        spawn_id,
                        canonical_spawn_metadata,
                        loaded_grid_creature_respawn_caches,
                        init_phase_shift,
                    )
                }
                wow_map::SpawnObjectType::AreaTrigger => None,
            }) else {
                summary.loader_blocked_or_missing += 1;
                return;
            };

            if object_type == wow_map::SpawnObjectType::GameObject
                && !records
                    .primary_record
                    .game_object()
                    .is_some_and(wow_entities::GameObject::spawned_by_default)
            {
                summary.gameobject_not_spawned_by_default_skips += 1;
                return;
            }

            for pre_add_record in records.pre_add_records {
                let _ = map.add_map_object_record_to_map_like_cpp(pre_add_record);
            }
            let mut primary_record = records.primary_record;
            if let Some(creature) = primary_record.creature_mut() {
                init_creature_motion(creature, canonical_spawn_metadata.waypoint_paths_like_cpp());
            }
            match map.add_map_object_record_to_map_like_cpp(primary_record) {
                Ok(_outcome) => {
                    summary.successful_loaded_grid_spawns += 1;
                }
                Err(_error) => {
                    summary.add_to_map_failures += 1;
                }
            }
        });
        summary.maps_matched += maps_matched_for_spawn;
        if maps_matched_for_spawn == 0 {
            summary.without_loaded_canonical_maps += 1;
        }
    }

    summary
}

pub fn game_event_spawn_creatures_and_gameobjects_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &mut spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_id: i16,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
    init_creature_motion: InitCreatureDefaultMotionFnLikeCpp,
) -> GameEventCreatureGameObjectSpawnSummaryLikeCpp {
    let Some(creature_guids) = canonical_spawn_metadata
        .game_event_creature_guids_like_cpp(event_id)
        .map(<[_]>::to_vec)
    else {
        return GameEventCreatureGameObjectSpawnSummaryLikeCpp {
            event_id,
            missing_event_creature_guids: true,
            missing_event_gameobject_guids: false,
            creature: GameEventObjectSpawnBucketSummaryLikeCpp::default(),
            gameobject: GameEventObjectSpawnBucketSummaryLikeCpp::default(),
        };
    };

    let creature = game_event_spawn_object_guid_list_for_event_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        wow_map::SpawnObjectType::Creature,
        &creature_guids,
        init_phase_shift,
        init_creature_motion,
    );

    let Some(gameobject_guids) = canonical_spawn_metadata
        .game_event_gameobject_guids_like_cpp(event_id)
        .map(<[_]>::to_vec)
    else {
        return GameEventCreatureGameObjectSpawnSummaryLikeCpp {
            event_id,
            missing_event_creature_guids: false,
            missing_event_gameobject_guids: true,
            creature,
            gameobject: GameEventObjectSpawnBucketSummaryLikeCpp::default(),
        };
    };

    let gameobject = game_event_spawn_object_guid_list_for_event_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        wow_map::SpawnObjectType::GameObject,
        &gameobject_guids,
        init_phase_shift,
        init_creature_motion,
    );

    GameEventCreatureGameObjectSpawnSummaryLikeCpp {
        event_id,
        missing_event_creature_guids: false,
        missing_event_gameobject_guids: false,
        creature,
        gameobject,
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct GameEventPoolSpawnSummaryLikeCpp {
    pub event_pool_ids_seen: usize,
    pub missing_pool_templates: usize,
    pub invalid_template_map_ids: usize,
    pub pools_without_loaded_canonical_maps: usize,
    pub maps_matched: usize,
    pub executed_loaded_grid_respawns: usize,
    pub blocked_loaded_grid_respawn_add_to_map: usize,
    pub pool_spawn_actions_skipped_unloaded_grid: usize,
    pub pool_spawn_actions_blocked_loaded_grid: usize,
    pub pool_spawn_action_load_plans: usize,
    pub pool_spawn_actions_missing_spawn_data: usize,
    pub pool_objects_removed: usize,
    pub pool_respawn_timers_removed: usize,
    pub pool_respawn_timers_missing: usize,
    pub pool_stale_index_entries: usize,
    pub pool_remove_errors: usize,
    pub pool_unsupported_action_kind: usize,
    pub blocked_pool_plan_errors: Vec<wow_map::PoolMgrPlanErrorLikeCpp>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct GameEventPoolEventSpawnSummaryLikeCpp {
    pub event_id: i16,
    pub missing_event_pool_ids: bool,
    pub pool_summary: GameEventPoolSpawnSummaryLikeCpp,
}

impl GameEventPoolSpawnSummaryLikeCpp {
    pub fn accumulate_spawn_summary_like_cpp(
        &mut self,
        summary: &wow_map::map::ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
    ) {
        self.executed_loaded_grid_respawns += summary.executed_loaded_grid_respawns;
        self.blocked_loaded_grid_respawn_add_to_map +=
            summary.blocked_loaded_grid_respawn_add_to_map;
        self.pool_spawn_actions_skipped_unloaded_grid +=
            summary.pool_spawn_actions_skipped_unloaded_grid;
        self.pool_spawn_actions_blocked_loaded_grid +=
            summary.pool_spawn_actions_blocked_loaded_grid;
        self.pool_spawn_action_load_plans += summary.pool_spawn_action_load_plans.len();
        self.pool_spawn_actions_missing_spawn_data += summary.pool_spawn_actions_missing_spawn_data;
        self.pool_objects_removed += summary.pool_objects_removed;
        self.pool_respawn_timers_removed += summary.pool_respawn_timers_removed;
        self.pool_respawn_timers_missing += summary.pool_respawn_timers_missing;
        self.pool_stale_index_entries += summary.pool_stale_index_entries;
        self.pool_remove_errors += summary.pool_remove_errors;
        self.pool_unsupported_action_kind += summary.pool_unsupported_action_kind;
        self.blocked_pool_plan_errors
            .extend(summary.blocked_pool_plan_errors.iter().copied());
    }
}

pub fn game_event_spawn_pools_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_pool_ids: &[u32],
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
    init_primary_records_motion: InitPrimaryRecordsDefaultMotionFnLikeCpp,
) -> GameEventPoolSpawnSummaryLikeCpp {
    let pool_mgr = canonical_spawn_metadata.pool_mgr_like_cpp();
    let mut summary = GameEventPoolSpawnSummaryLikeCpp::default();

    for &pool_id in event_pool_ids {
        summary.event_pool_ids_seen += 1;
        let Some(pool_template) = pool_mgr.pool_template_like_cpp(pool_id) else {
            summary.missing_pool_templates += 1;
            continue;
        };
        let Ok(map_id) = u32::try_from(pool_template.map_id) else {
            summary.invalid_template_map_ids += 1;
            continue;
        };

        let mut maps_matched_for_pool = 0usize;
        manager.do_for_all_maps_mut(|managed_map| {
            if managed_map.map_id() != map_id {
                return;
            }
            maps_matched_for_pool += 1;
            match managed_map
                .map_mut()
                .spawn_pool_loaded_grid_records_like_cpp(
                    pool_mgr,
                    pool_id,
                    canonical_spawn_metadata.spawn_store(),
                    wow_map::pool_explicit_roll_like_cpp,
                    wow_map::pool_choose_equal_indices_like_cpp,
                    |map, object_type, spawn_id| match object_type {
                        wow_map::SpawnObjectType::Creature => {
                            build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(
                                map,
                                object_type,
                                spawn_id,
                                canonical_spawn_metadata,
                                loaded_grid_creature_respawn_caches,
                                init_phase_shift,
                            )
                        }
                        wow_map::SpawnObjectType::GameObject => {
                            build_loaded_grid_gameobject_respawn_record_like_cpp(
                                map,
                                object_type,
                                spawn_id,
                                canonical_spawn_metadata,
                                loaded_grid_creature_respawn_caches,
                                init_phase_shift,
                            )
                        }
                        wow_map::SpawnObjectType::AreaTrigger => None,
                    },
                ) {
                Ok(map_summary) => {
                    init_primary_records_motion(
                        managed_map.map_mut(),
                        canonical_spawn_metadata.waypoint_paths_like_cpp(),
                        &map_summary.loaded_grid_primary_records,
                    );
                    summary.accumulate_spawn_summary_like_cpp(&map_summary);
                }
                Err(error) => summary.blocked_pool_plan_errors.push(error),
            }
        });
        summary.maps_matched += maps_matched_for_pool;
        if maps_matched_for_pool == 0 {
            summary.pools_without_loaded_canonical_maps += 1;
        }
    }

    summary
}

pub fn game_event_spawn_pools_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_id: i16,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
    init_primary_records_motion: InitPrimaryRecordsDefaultMotionFnLikeCpp,
) -> GameEventPoolEventSpawnSummaryLikeCpp {
    let Some(event_pool_ids) = canonical_spawn_metadata.game_event_pool_ids_like_cpp(event_id)
    else {
        return GameEventPoolEventSpawnSummaryLikeCpp {
            event_id,
            missing_event_pool_ids: true,
            pool_summary: GameEventPoolSpawnSummaryLikeCpp::default(),
        };
    };

    GameEventPoolEventSpawnSummaryLikeCpp {
        event_id,
        missing_event_pool_ids: false,
        pool_summary: game_event_spawn_pools_like_cpp(
            manager,
            canonical_spawn_metadata,
            loaded_grid_creature_respawn_caches,
            event_pool_ids,
            init_phase_shift,
            init_primary_records_motion,
        ),
    }
}

pub fn game_event_spawn_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &mut spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_id: i16,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
    init_creature_motion: InitCreatureDefaultMotionFnLikeCpp,
    init_primary_records_motion: InitPrimaryRecordsDefaultMotionFnLikeCpp,
) -> GameEventSpawnForEventSummaryLikeCpp {
    let non_pool = game_event_spawn_creatures_and_gameobjects_for_event_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        event_id,
        init_phase_shift,
        init_creature_motion,
    );
    let pool_skipped_due_to_non_pool_bucket =
        non_pool.missing_event_creature_guids || non_pool.missing_event_gameobject_guids;
    let pool = if pool_skipped_due_to_non_pool_bucket {
        GameEventPoolEventSpawnSummaryLikeCpp {
            event_id,
            missing_event_pool_ids: false,
            pool_summary: GameEventPoolSpawnSummaryLikeCpp::default(),
        }
    } else {
        game_event_spawn_pools_for_event_like_cpp(
            manager,
            canonical_spawn_metadata,
            loaded_grid_creature_respawn_caches,
            event_id,
            init_phase_shift,
            init_primary_records_motion,
        )
    };

    GameEventSpawnForEventSummaryLikeCpp {
        event_id,
        non_pool,
        pool_skipped_due_to_non_pool_bucket,
        pool,
    }
}
