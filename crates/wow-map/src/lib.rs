pub mod cell;
pub mod coords;
pub mod corpse_decay;
pub mod creature_lifecycle_events;
pub mod creature_respawn_queue;
pub mod formation_groups;
pub mod grid;
pub mod grid_map;
pub mod grid_unload;
pub mod manager;
pub mod map;
pub(crate) mod map_rules;
pub mod object_grid_loader;
pub mod personal_phase;
pub mod pool;
pub mod spawn;
pub mod terrain;
pub mod transport;
pub mod vmap;
pub mod weather;
mod zone_dynamic_info;

use std::fmt;

pub use cell::{Cell, CellArea, GridObjectGuids, WorldObjectGuids, calculate_cell_area_like_cpp};
pub use coords::{
    CellCoord, GridCoord, MAX_NUMBER_OF_CELLS, MAX_NUMBER_OF_GRIDS, SIZE_OF_GRID_CELL,
    SIZE_OF_GRIDS, TOTAL_NUMBER_OF_CELLS_PER_MAP, cell_to_grid_local, compute_cell_coord,
    compute_cell_coord_with_offset, compute_grid_coord, compute_grid_coord_simple,
    is_valid_map_coord, normalize_map_coord,
};
pub use corpse_decay::{
    CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP, RemoveOldCorpsesOutcomeLikeCpp,
    push_pending_corpse_decay_dirty_maps_like_cpp, take_pending_corpse_decay_dirty_maps_like_cpp,
};
pub use creature_lifecycle_events::{CreatureModuleEventKindLikeCpp, CreatureModuleEventLikeCpp};
pub use formation_groups::{
    FORMATION_FLAG_IDLE_IN_FORMATION_LIKE_CPP, FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP,
    FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP, FORMATION_FLAG_MEMBERS_ASSIST_MEMBER_LIKE_CPP,
    PendingDestructibleGateDestroyedLikeCpp, PendingGameObjectGameEventLikeCpp,
    clear_pending_destructible_gates_for_tests_like_cpp,
    clear_pending_game_object_game_events_for_tests_like_cpp,
    push_pending_destructible_gate_destroyed_like_cpp,
    push_pending_game_object_game_events_like_cpp,
    take_pending_destructible_gates_destroyed_like_cpp,
    take_pending_game_object_game_events_like_cpp,
};
pub use grid::{
    DEFAULT_VISIBILITY_NOTIFY_PERIOD, GridInfo, GridStateKind, MapGridHost, NGrid, PeriodicTimer,
    TimeTracker, update_grid_state,
};
pub use grid_unload::{
    GridObjectKind, GridUnloadAction, GridUnloadApplyOutcome, GridUnloadEntityStore,
    GuidGridUnloadLifecycle, apply_grid_unload_action, apply_grid_unload_actions,
    object_grid_cleaner, object_grid_evacuator, object_grid_stoper, object_grid_unloader,
};
pub use manager::{
    CreateMapDecision, CreateMapDifficultyContext, CreateMapEntryContext, CreateMapEntryKind,
    CreateMapGroupContext, CreateMapInstanceLockContext, CreateMapPlayerContext,
    CreateMapSideEffect, ExistingInstanceMapContext, InstanceIdAllocator,
    InstanceResetMapSnapshotLikeCpp, InstanceResetResultLikeCpp, MIN_GRID_DELAY_MS,
    MIN_MAP_UPDATE_DELAY_MS, ManagedMap, ManagedMapInnerLikeCpp, ManagedMapKind,
    MapCreatureUpdateOwnerLikeCpp, MapManager, MapObjectUpdateSelectionLikeCpp,
    MapSessionPassParticipantLikeCpp, MapTickBeginLikeCpp, MapTickCoordinationStateLikeCpp,
    MapTickDestroyedMapLikeCpp, MapTickParticipantLikeCpp, MapTickPlanLikeCpp,
    MapTickResumeLikeCpp, MapUnloadBlockedLikeCpp, MapUpdater, PlayerHandle, PlayerOwnerError,
    PlayerResidenceLikeCpp, PlayerVisibilityRefreshIntentLikeCpp,
};
mod player_corpse_types;
mod visibility_plans;
pub use grid_map::RawGridLiquidSampleLikeCpp;
pub use map::{
    AIRelocationPlan, ActiveObjectKind, AddToMapError, AddToMapOutcome,
    CheckRespawnCompositeOutcomeLikeCpp, CheckRespawnLinkedRespawnGuardOutcomeLikeCpp,
    CreatureDelayedRelocationVisibilityPlan, CreatureRelocationVisibilityPlan,
    CreatureVisibilityDestroyRecipientsLikeCpp, DelayedCreatureRelocationContext,
    DelayedPlayerRelocationContext, DelayedUnitRelocationCellPlan,
    DelayedUnitRelocationForCellsPlan, DelayedUnitRelocationPlan,
    DelayedUnitRelocationVisibilityPlans, GameEventNpcFlagValuesUpdateLikeCpp, GridLifecycle,
    LentCreatureOriginLikeCpp, LentCreatureReturnLikeCpp, Map, MapCommandKindLikeCpp,
    MapCommandLikeCpp, MapCommandOutcomeLikeCpp, MapCommandStatusLikeCpp, MapObjectCellMoveState,
    MapObjectMoveListEntry, MapObjectMoveListPlan, MapObjectRelocationError,
    MapObjectRelocationOutcome, MapObjectStoreError, MapPetCombatStopOutcomeLikeCpp,
    MapUpdatePlayerSources, MapUpdateVisitPlan, NearbyCellGuids, NearbyCellVisitCenter,
    NearbyCellVisitPlan, NoopGridLifecycle, NoopTerrainGridLoader, ObjectUpdatePlan,
    ObjectVisibilityDestroyRecipientsLikeCpp, PlayerDelayedRelocationVisibilityPlan,
    PlayerRelocationVisibilityPlan, ProcessRelocationNotifiesOutcome, RelocationNotifyProcessPlan,
    RemoveFromMapError, RemoveFromMapOutcome, ResetNotifyFlagsOutcome, SpawnedPoolDataErrorLikeCpp,
    SpawnedPoolDataLikeCpp, TerrainGridLoader, cell_from_grid_center, cell_from_world,
    is_grid_id_loaded,
};
pub use object_grid_loader::{
    CorpseCellStore, CorpseGridObject, GridSpawnLoadFilter, LoadAllGridSpawns,
    ObjectGridLoadCounts, ObjectGridLoader, SpawnGridLifecycle,
};
pub use personal_phase::{
    MultiPersonalPhaseTracker, PERSONAL_PHASE_DELETE_TIME_DEFAULT_MS, PersonalPhaseSpawns,
    PhaseRef, PhaseShift, PlayerPersonalPhasesTracker,
};
pub use player_corpse_types::{CORPSE_FLAG_BONES_LIKE_CPP, ConvertCorpseToBonesOutcomeLikeCpp};
pub use pool::{
    PoolDespawnObjectPlanLikeCpp, PoolDespawnPoolPlanLikeCpp, PoolGroupLikeCpp,
    PoolInitForMapErrorKindLikeCpp, PoolInitForMapErrorLikeCpp, PoolInitForMapPlanLikeCpp,
    PoolMemberKindLikeCpp, PoolMgrLikeCpp, PoolMgrPlanErrorLikeCpp, PoolMgrPlanSkipReasonLikeCpp,
    PoolObjectLikeCpp, PoolRelationRemovalLikeCpp, PoolSpawnObjectActionLikeCpp,
    PoolSpawnObjectPlanLikeCpp, PoolSpawnPoolPlanLikeCpp, PoolTemplateDataLikeCpp,
    PoolTypedDespawnPlanLikeCpp, PoolTypedSpawnPlanLikeCpp, linked_respawn_jitter_secs_like_cpp,
    pool_choose_equal_indices_like_cpp, pool_explicit_roll_like_cpp,
};
pub use spawn::{
    AddRespawnInfoOutcomeLikeCpp, CellSpawnGuids, CheckRespawnOutcomeLikeCpp,
    CheckRespawnSpawnGroupGuardOutcomeLikeCpp, Difficulty, LinkedRespawnLoadIssueKindLikeCpp,
    LinkedRespawnLoadIssueLikeCpp, LinkedRespawnLoadReportLikeCpp, LinkedRespawnRowLikeCpp,
    LinkedRespawnStoreLikeCpp, LinkedRespawnTypeLikeCpp, PersonalSpawnMapKey,
    ProcessRespawnActionLikeCpp, RespawnInfoLikeCpp, RespawnStoreLikeCpp, SpawnData,
    SpawnGridLoadStateLikeCpp, SpawnGroupActiveChange, SpawnGroupFlags, SpawnGroupRuntimeState,
    SpawnGroupTemplateData, SpawnId, SpawnMapKey, SpawnObjectType, SpawnPosition, SpawnStore,
};
pub use terrain::{GridMapTerrain, VMAP_INVALID_HEIGHT_VALUE};
pub use transport::{
    LiveTransportLegTransitionLikeCpp, LiveTransportSnapshotLikeCpp,
    MapTransportRuntimeDrainLikeCpp, PendingTransportGameEventLikeCpp,
    PendingTransportTeleportLikeCpp, TransportSpawnDefinitionLikeCpp,
    clear_pending_transport_game_events_for_tests_like_cpp,
    clear_pending_transport_teleports_for_tests_like_cpp,
    global_transport_spawn_by_guid_low_like_cpp, global_transport_spawns_for_map_like_cpp,
    install_global_transport_catalog_like_cpp, push_pending_transport_game_events_like_cpp,
    queue_pending_transport_teleport_like_cpp, remove_global_transport_spawn_like_cpp,
    take_pending_transport_game_events_like_cpp,
    take_pending_transport_teleport_for_player_like_cpp, upsert_global_transport_spawn_like_cpp,
};
pub use vmap::{
    Bih, CHECK_TREE_PERIOD_MS_LIKE_CPP, DynamicGameObjectSnapshotLikeCpp, DynamicMapTree,
    GameObjectModel, GameObjectModelData, GameObjectModelList, GroupModel, LIQUID_TILE_SIZE,
    LocationInfo, MOD_HAS_BOUND, MOD_M2, MOD_PARENT_SPAWN, MeshTriangle, ModelIgnoreFlags,
    ModelInstance, ModelSpawn, SharedStaticVMapLineOfSightProvider, StaticMapTree,
    StaticVMapLineOfSightProvider, StaticVMapManager, VMAP_DISABLE_AREAFLAG, VMAP_DISABLE_HEIGHT,
    VMAP_DISABLE_LIQUIDSTATUS, VMAP_DISABLE_LOS, VMAP_MAGIC, VMapAreaAndLiquidData, VMapAreaInfo,
    VMapLineOfSightEndpoint, VMapLineOfSightQuery, VMapLiquidInfo, VMapPosition, WorldModel,
};

pub use weather::{
    DEFAULT_CHANGE_WEATHER_INTERVAL_MS_LIKE_CPP, PendingZoneWeatherBroadcastLikeCpp,
    WEATHER_SEASONS_LIKE_CPP, WEATHER_STATE_BLACKRAIN_LIKE_CPP, WEATHER_STATE_FINE_LIKE_CPP,
    WEATHER_STATE_HEAVY_RAIN_LIKE_CPP, WEATHER_STATE_HEAVY_SANDSTORM_LIKE_CPP,
    WEATHER_STATE_HEAVY_SNOW_LIKE_CPP, WEATHER_STATE_LIGHT_RAIN_LIKE_CPP,
    WEATHER_STATE_LIGHT_SANDSTORM_LIKE_CPP, WEATHER_STATE_LIGHT_SNOW_LIKE_CPP,
    WEATHER_STATE_MEDIUM_RAIN_LIKE_CPP, WEATHER_STATE_MEDIUM_SANDSTORM_LIKE_CPP,
    WEATHER_STATE_MEDIUM_SNOW_LIKE_CPP, WEATHER_STATE_THUNDERS_LIKE_CPP,
    WeatherRuntimeConfigLikeCpp, WeatherSeasonChancesLikeCpp, WeatherTypeLikeCpp,
    WeatherZoneDataLikeCpp, ZoneWeatherStateMachineLikeCpp, clamp_weather_intensity_like_cpp,
    global_weather_config_like_cpp, global_weather_data_for_zone_like_cpp,
    install_global_weather_data_like_cpp, remove_global_weather_zone_like_cpp,
    set_global_weather_config_like_cpp, upsert_global_weather_zone_like_cpp,
    weather_season_for_unix_time_like_cpp, weather_state_for_type_and_intensity_like_cpp,
};

/// Key used by `MapManager` for world and instance map lookup.
///
/// C++ ref: `Maps/MapManager.h`, `using MapKey = std::pair<uint32, uint32>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MapKey {
    pub map_id: u32,
    pub instance_id: u32,
}

impl MapKey {
    pub const fn new(map_id: u32, instance_id: u32) -> Self {
        Self {
            map_id,
            instance_id,
        }
    }
}

impl fmt::Display for MapKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MapKey({}, {})", self.map_id, self.instance_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_key_keeps_trinity_uint32_shape() {
        let key = MapKey::new(u32::MAX, 42);
        assert_eq!(key.map_id, u32::MAX);
        assert_eq!(key.instance_id, 42);
        assert_eq!(key.to_string(), "MapKey(4294967295, 42)");
    }

    #[test]
    fn map_key_orders_like_std_pair_for_range_queries() {
        let mut keys = [
            MapKey::new(571, 3),
            MapKey::new(0, 0),
            MapKey::new(571, 1),
            MapKey::new(1, 0),
        ];
        keys.sort();

        assert_eq!(
            keys,
            [
                MapKey::new(0, 0),
                MapKey::new(1, 0),
                MapKey::new(571, 1),
                MapKey::new(571, 3),
            ]
        );
    }
}
