use super::super::*;
pub(crate) use wow_world_spawn::game_event_spawn::{
    GameEventCreatureGameObjectSpawnSummaryLikeCpp, GameEventPoolEventSpawnSummaryLikeCpp,
    GameEventPoolSpawnSummaryLikeCpp, GameEventSpawnForEventSummaryLikeCpp,
};

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn game_event_spawn_creatures_and_gameobjects_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &mut spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_id: i16,
) -> GameEventCreatureGameObjectSpawnSummaryLikeCpp {
    wow_world_spawn::game_event_spawn::game_event_spawn_creatures_and_gameobjects_for_event_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        event_id,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
        initialize_loaded_grid_creature_default_motion_like_cpp,
    )
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn game_event_spawn_pools_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_pool_ids: &[u32],
) -> GameEventPoolSpawnSummaryLikeCpp {
    wow_world_spawn::game_event_spawn::game_event_spawn_pools_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        event_pool_ids,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
        initialize_loaded_grid_primary_records_default_motion_like_cpp,
    )
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn game_event_spawn_pools_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_id: i16,
) -> GameEventPoolEventSpawnSummaryLikeCpp {
    wow_world_spawn::game_event_spawn::game_event_spawn_pools_for_event_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        event_id,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
        initialize_loaded_grid_primary_records_default_motion_like_cpp,
    )
}

pub(crate) fn game_event_spawn_for_event_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &mut spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    event_id: i16,
) -> GameEventSpawnForEventSummaryLikeCpp {
    wow_world_spawn::game_event_spawn::game_event_spawn_for_event_like_cpp(
        manager,
        canonical_spawn_metadata,
        loaded_grid_creature_respawn_caches,
        event_id,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
        initialize_loaded_grid_creature_default_motion_like_cpp,
        initialize_loaded_grid_primary_records_default_motion_like_cpp,
    )
}

pub(crate) fn apply_canonical_spawn_group_condition_update_loaded_grid_records_like_cpp(
    managed_map: &mut wow_map::ManagedMap,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    condition_store: &wow_data::ConditionEntriesByTypeStore,
    loaded_grid_creature_respawn_caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Vec<wow_map::map::SpawnGroupConditionUpdateOutcomeLikeCpp> {
    let map_id = managed_map.map_id();
    let instance_id = managed_map.instance_id();
    let difficulty_id = u32::from(managed_map.map().spawn_mode());
    let groups = canonical_spawn_metadata.spawn_group_templates_for_map_like_cpp(map_id);
    if groups.is_empty() {
        debug!(
            map_id,
            instance_id,
            difficulty_id,
            "UpdateSpawnGroupConditions loaded-grid helper found no spawn groups for map"
        );
        return Vec::new();
    }

    let group_templates = groups
        .iter()
        .map(|(_group_id, template)| *template)
        .collect::<Vec<_>>();
    let groups_evaluated = group_templates.len();
    let map_ref = ConditionMapRef::new(map_id, instance_id);
    let map_state = ConditionMapStateSnapshot {
        active_event_ids: &[],
        world_states: &[],
        difficulty_id,
        instance_data: &[],
        instance_data64: &[],
        boss_states: &[],
        scenario_step_id: None,
    };
    let outcomes = managed_map
        .map_mut()
        .apply_update_spawn_group_conditions_loaded_grid_records_like_cpp(
            group_templates,
            canonical_spawn_metadata.spawn_store(),
            |group| {
                is_spawn_group_meeting_map_conditions_like_cpp(
                    condition_store,
                    group.group_id,
                    map_ref,
                    Some(map_state),
                    &[],
                )
            },
            |map, object_type, spawn_id, force| match object_type {
                wow_map::SpawnObjectType::Creature => {
                    let _ = force;
                    // C++ `UpdateSpawnGroupConditions -> SpawnGroupSpawn(spawnGroupId)`
                    // uses default `force=false`; `wow-map` has already filtered active
                    // respawn timers before calling this loaded-grid LoadFromDB seam.
                    build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(
                        map,
                        object_type,
                        spawn_id,
                        canonical_spawn_metadata,
                        loaded_grid_creature_respawn_caches,
                    )
                }
                wow_map::SpawnObjectType::GameObject => {
                    let _ = force;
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
    let applied_set_inactive = outcomes
        .iter()
        .filter(|outcome| outcome.applied_change.is_some())
        .count();
    let planned_spawn = outcomes
        .iter()
        .filter(|outcome| {
            matches!(
                outcome.action,
                wow_map::map::SpawnGroupConditionActionLikeCpp::Spawn { .. }
            )
        })
        .count();
    let planned_despawn = outcomes
        .iter()
        .filter(|outcome| {
            matches!(
                outcome.action,
                wow_map::map::SpawnGroupConditionActionLikeCpp::Despawn { .. }
            )
        })
        .count();
    debug!(
        map_id,
        instance_id,
        difficulty_id,
        groups_evaluated,
        outcomes = outcomes.len(),
        applied_set_inactive,
        planned_spawn,
        planned_despawn,
        "Applied C++ UpdateSpawnGroupConditions loaded-grid SpawnGroupSpawn helper to canonical map"
    );

    outcomes
}
