use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameObjectUpdateStatusLikeCpp {
    Updated,
    DespawnRemoveQueued,
    DespawnPoolUpdated,
    MissingGameObject,
    NotGameObject,
    NotInWorld,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameObjectUpdateOutcomeLikeCpp {
    pub game_object_guid: ObjectGuid,
    pub diff_ms: u32,
    pub status: GameObjectUpdateStatusLikeCpp,
    pub despawn_delay_before_ms: Option<u32>,
    pub despawn_delay_after_ms: Option<u32>,
    pub despawn_respawn_time_secs: Option<u32>,
    pub world_update_would_run: bool,
    pub ai_update_not_represented: bool,
    pub go_type_impl_update_not_represented: bool,
    pub despawn_or_unsummon_requested: bool,
    pub entity_update: Option<EntityGameObjectUpdateOutcomeLikeCpp>,
    pub remove_list: Option<AddObjectToRemoveListOutcomeLikeCpp>,
    pub linked_trap_guid: Option<ObjectGuid>,
    pub linked_trap_removed: bool,
    pub linked_trap_remove_queued: bool,
    pub linked_trap_missing_or_self: bool,
    pub loot_cleared: bool,
    pub goober_spell_cast_spell_id: Option<u32>,
    pub goober_spell_casts_represented: usize,
    pub goober_users_cleared: bool,
    pub goober_state_reset: bool,
    pub goober_nodespawn_return: bool,
    pub non_consumed_chest_or_goober_return: bool,
    pub non_consumed_restock_armed: bool,
    pub non_consumed_set_ready: bool,
    pub non_consumed_update_visibility_represented: bool,
    pub non_consumed_update_dynamic_flags_represented: bool,
    pub non_consumed_source_missing: bool,
    pub summoned_expired_delete: bool,
    pub summoned_expired_respawn_time_zeroed: bool,
    pub summoned_expired_despawn_represented: bool,
    pub summoned_expired_go_state_ready: bool,
    pub new_flag_drop_owner_in_base_command_represented: bool,
    pub new_flag_drop_owner_missing_or_empty: bool,
    pub new_flag_drop_owner_wrong_kind: bool,
    pub new_flag_drop_owner_not_new_flag: bool,
    pub generic_not_ready: bool,
    pub generic_capture_point_removed_represented: bool,
    pub generic_visual_despawn_represented: bool,
    pub generic_flags_restored_represented: bool,
    pub generic_zero_respawn_delay_return: bool,
    pub generic_despawn_at_action_source_missing: bool,
    pub generic_respawn_scheduled_time: Option<i64>,
    pub generic_spawned_by_default_branch: bool,
    pub generic_temporary_respawn_zeroed: bool,
    pub generic_respawn_timer_add: Option<AddRespawnInfoOutcomeLikeCpp>,
    pub generic_respawn_save_missing_spawn_id: bool,
    pub generic_respawn_save_missing_gameobject_data: bool,
    pub generic_respawn_compatibility_db_only_represented: bool,
    pub generic_visibility_on_destroy_represented: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameObjectDeleteOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub remove_from_owner: Option<GameObjectRemoveFromOwnerOutcomeLikeCpp>,
    pub capture_point_packet_represented: bool,
    pub despawn_packet_represented: bool,
    pub go_state_ready: bool,
    pub flags_restored: bool,
    pub pool_update_represented: bool,
    pub pool_update_plan: Option<PoolTypedSpawnPlanLikeCpp>,
    pub pool_update_error: Option<PoolMgrPlanErrorLikeCpp>,
    pub pool_update_summary: Option<ProcessRespawnsSafeSideEffectsSummaryLikeCpp>,
    pub remove_list: Option<AddObjectToRemoveListOutcomeLikeCpp>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameObjectVisibilityOnDestroyGuidsLikeCpp {
    guids: Vec<ObjectGuid>,
}

impl GameObjectVisibilityOnDestroyGuidsLikeCpp {
    pub fn push(&mut self, guid: ObjectGuid) {
        self.guids.push(guid);
    }

    pub fn iter(&self) -> impl Iterator<Item = &ObjectGuid> {
        self.guids.iter()
    }

    pub fn as_slice(&self) -> &[ObjectGuid] {
        self.guids.as_slice()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameObjectVisualDespawnGuidsLikeCpp {
    guids: Vec<ObjectGuid>,
}

impl GameObjectVisualDespawnGuidsLikeCpp {
    pub fn push(&mut self, guid: ObjectGuid) {
        self.guids.push(guid);
    }

    pub fn iter(&self) -> impl Iterator<Item = &ObjectGuid> {
        self.guids.iter()
    }

    pub fn as_slice(&self) -> &[ObjectGuid] {
        self.guids.as_slice()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameObjectCapturePointRemovedGuidsLikeCpp {
    guids: Vec<ObjectGuid>,
}

impl GameObjectCapturePointRemovedGuidsLikeCpp {
    pub fn push(&mut self, guid: ObjectGuid) {
        self.guids.push(guid);
    }

    pub fn iter(&self) -> impl Iterator<Item = &ObjectGuid> {
        self.guids.iter()
    }

    pub fn as_slice(&self) -> &[ObjectGuid] {
        self.guids.as_slice()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameObjectsUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub despawn_remove_queued: usize,
    pub despawn_pool_updated: usize,
    pub missing_or_stale: usize,
    pub not_game_object: usize,
    pub not_in_world: usize,
    pub linked_traps_removed: usize,
    pub linked_traps_remove_queued: usize,
    pub loot_cleared: usize,
    pub goober_spell_casts_represented: usize,
    pub goober_users_cleared: usize,
    pub goober_state_reset: usize,
    pub goober_nodespawn_returns: usize,
    pub non_consumed_chest_or_goober_returns: usize,
    pub non_consumed_restock_armed: usize,
    pub non_consumed_set_ready: usize,
    pub non_consumed_update_visibility_represented: usize,
    pub non_consumed_update_dynamic_flags_represented: usize,
    pub non_consumed_source_missing: usize,
    pub summoned_expired_deletes: usize,
    pub summoned_expired_respawn_time_zeroed: usize,
    pub summoned_expired_despawn_represented: usize,
    pub summoned_expired_go_state_ready: usize,
    pub new_flag_drop_owner_in_base_commands_represented: usize,
    pub new_flag_drop_owner_missing_or_empty: usize,
    pub new_flag_drop_owner_wrong_kind: usize,
    pub new_flag_drop_owner_not_new_flag: usize,
    pub generic_not_ready: usize,
    pub generic_capture_point_removed_represented: usize,
    pub generic_capture_point_removed_guids: GameObjectCapturePointRemovedGuidsLikeCpp,
    pub generic_visual_despawn_represented: usize,
    pub generic_visual_despawn_guids: GameObjectVisualDespawnGuidsLikeCpp,
    pub generic_flags_restored_represented: usize,
    pub generic_zero_respawn_delay_returns: usize,
    pub generic_despawn_at_action_source_missing: usize,
    pub generic_respawn_scheduled: usize,
    pub generic_spawned_by_default_branches: usize,
    pub generic_temporary_respawn_zeroed: usize,
    pub generic_respawn_timer_added: usize,
    pub generic_respawn_save_missing_spawn_id: usize,
    pub generic_respawn_save_missing_gameobject_data: usize,
    pub generic_respawn_compatibility_db_only_represented: usize,
    /// C++ `GameObject::SaveRespawnTime` DB side effects produced this update.
    /// Compatibility mode writes DB-only; non-compat mode also owns a map timer.
    pub respawn_db_saves: Vec<RespawnInfoLikeCpp>,
    pub generic_visibility_on_destroy_represented: usize,
    pub generic_visibility_on_destroy_guids: GameObjectVisibilityOnDestroyGuidsLikeCpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportUpdateStatusLikeCpp {
    Updated,
    UnsupportedNoPeriod,
    MissingTransport,
    NotTransport,
    NotInWorld,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransportUpdateOutcomeLikeCpp {
    pub transport_guid: ObjectGuid,
    pub diff_ms: u32,
    pub now_ms: u64,
    pub current_map_id: u32,
    pub status: TransportUpdateStatusLikeCpp,
    pub period_ms: Option<u32>,
    pub path_progress_before_ms: Option<u32>,
    pub path_progress_after_ms: Option<u32>,
    pub timer_ms: Option<u32>,
    pub expected_map_matches_current_map: bool,
    pub position_update_due: bool,
    pub position_update_represented: bool,
    pub just_stopped: bool,
    pub entity_update: Option<TransportUpdateLikeCpp>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TransportsUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub unsupported_no_period: usize,
    pub missing_or_stale: usize,
    pub not_transport: usize,
    pub not_in_world: usize,
    pub position_updates_represented: usize,
    pub just_stopped: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureUpdateStatusLikeCpp {
    Updated,
    MissingCreature,
    NotCreature,
    NotInWorld,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatureUpdateOutcomeLikeCpp {
    pub creature_guid: ObjectGuid,
    pub diff_ms: u32,
    pub now_secs: i64,
    pub status: CreatureUpdateStatusLikeCpp,
    pub plan: Option<CreatureRuntimePlan>,
    pub actions_recorded: usize,
}

/// Owned projection of the transform/vitals fields read most often by systems
/// outside the canonical entity owner.
///
/// C++ resolves the live `Creature*` through `Map::_objectsStore`
/// (`Map.cpp:3444-3447`) and reads position, combat reach, and Unit health
/// directly (`Position.h:77-84`, `Unit.h:681,757-758`). Rust returns a value
/// snapshot so no storage borrow, `MapObjectRecord`, or future ECS guard can
/// escape [`EntityWorld`]. Absence remains `None`; this projection never
/// fabricates a default creature or zero-valued vitals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreatureTransformVitalsSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub map_id: u32,
    pub instance_id: u32,
    pub position: Position,
    pub combat_reach: f32,
    pub health: u64,
    pub max_health: u64,
    pub is_alive: bool,
    pub is_in_world: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CreatureUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub skipped_missing: usize,
    pub skipped_non_creature: usize,
    pub skipped_not_in_world: usize,
    pub actions_recorded: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaTriggerUpdateStatusLikeCpp {
    Updated,
    ExpiredRemoveQueued,
    MissingAreaTrigger,
    NotAreaTrigger,
    NotInWorld,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaTriggerUpdateOutcomeLikeCpp {
    pub area_trigger_guid: ObjectGuid,
    pub elapsed_ms: u32,
    pub status: AreaTriggerUpdateStatusLikeCpp,
    pub duration_before_ms: Option<i32>,
    pub duration_after_ms: Option<i32>,
    pub time_since_created_before_ms: Option<u32>,
    pub time_since_created_after_ms: Option<u32>,
    pub non_static_movement_would_run: bool,
    pub ai_update_would_run: bool,
    pub target_list_update_would_run: bool,
    pub remove_list: Option<AddObjectToRemoveListOutcomeLikeCpp>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AreaTriggersUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub expired_remove_queued: usize,
    pub missing_or_stale: usize,
    pub not_area_trigger: usize,
    pub not_in_world: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveAllAreaTriggersForCasterOutcomeLikeCpp {
    pub caster_guid: ObjectGuid,
    pub candidates: usize,
    pub removed: usize,
    pub missing_or_stale: usize,
    pub remove_errors: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationUpdateStatusLikeCpp {
    Updated,
    ExpiredRemoveQueued,
    MissingConversation,
    NotConversation,
    NotInWorld,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationUpdateOutcomeLikeCpp {
    pub conversation_guid: ObjectGuid,
    pub elapsed_ms: u32,
    pub status: ConversationUpdateStatusLikeCpp,
    pub duration_before_ms: Option<i32>,
    pub duration_after_ms: Option<i32>,
    pub script_update_would_run: bool,
    pub world_update_would_run: bool,
    pub remove_list: Option<AddObjectToRemoveListOutcomeLikeCpp>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ConversationsUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub expired_remove_queued: usize,
    pub missing_or_stale: usize,
    pub not_conversation: usize,
    pub not_in_world: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneObjectUpdateContextLikeCpp {
    pub creator_exists: bool,
    pub linked_aura_exists: bool,
}

impl Default for SceneObjectUpdateContextLikeCpp {
    fn default() -> Self {
        Self {
            creator_exists: true,
            linked_aura_exists: true,
        }
    }
}

impl SceneObjectUpdateContextLikeCpp {
    /// Conservative represented default for live `ManagedMap::update`: until real
    /// `ObjectAccessor::GetUnit` and Aura lookup by spell/cast id exist, do not
    /// delete map-owned SceneObjects merely because that runtime is absent.
    pub fn represented_default_for(scene_object: &SceneObject) -> Self {
        let _has_spell_cast = !scene_object.created_by_spell_cast().is_empty();
        Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneObjectUpdateStatusLikeCpp {
    Updated,
    RemoveQueued,
    MissingSceneObject,
    NotSceneObject,
    NotInWorld,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneObjectUpdateOutcomeLikeCpp {
    pub scene_object_guid: ObjectGuid,
    pub elapsed_ms: u32,
    pub status: SceneObjectUpdateStatusLikeCpp,
    pub owner_guid: Option<ObjectGuid>,
    pub created_by_spell_cast: Option<ObjectGuid>,
    pub creator_exists: bool,
    pub linked_aura_exists: bool,
    pub world_update_would_run: bool,
    pub should_be_removed: bool,
    pub remove_list: Option<RemoveListOutcomeLikeCpp>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SceneObjectsUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub remove_queued: usize,
    pub missing_or_stale: usize,
    pub not_scene_object: usize,
    pub not_in_world: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FarsightDynamicObjectCreateStatusLikeCpp {
    Created,
    MissingCasterPlayer,
    CasterNotInWorld,
    CasterWrongMap,
    InvalidDestination,
    MapIdNotRepresentableInGuid,
    SpellIdNotRepresentable,
    CastTimeNotRepresentable,
    GuidSequenceError(MapGuidSequenceErrorLikeCpp),
    DynamicObjectRecordError(ObjectAccessorError),
    AddToMapError,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FarsightDynamicObjectCreateOutcomeLikeCpp {
    pub status: FarsightDynamicObjectCreateStatusLikeCpp,
    pub caster_player_guid: ObjectGuid,
    pub dynamic_object_guid: Option<ObjectGuid>,
    pub low_guid: Option<i64>,
    pub add_to_map: Option<AddToMapOutcome>,
    pub caster_viewpoint: Option<DynamicObjectCasterViewpointOutcomeLikeCpp>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RemoveAllObjectsInRemoveListOutcomeLikeCpp {
    pub switch_processed: usize,
    pub switch_executed: usize,
    pub switch_missing_or_stale: usize,
    pub switch_unsupported_kinds: usize,
    pub switch_permanent_world_objects: usize,
    pub switch_invalid_or_unloaded_grid: usize,
    pub processed: usize,
    pub removed: usize,
    pub missing_or_stale: usize,
    pub remove_errors: usize,
    pub unsupported_kinds: usize,
    pub creature_second_cleanup_count: usize,
    pub dynamic_object_remove_aura_cleanup_count: usize,
    pub dynamic_object_unbound_caster_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveAllDynamicObjectsForCasterOutcomeLikeCpp {
    pub caster_guid: ObjectGuid,
    pub candidates: usize,
    pub removed: usize,
    pub missing_or_stale: usize,
    pub remove_errors: usize,
    pub dynamic_object_remove_aura_cleanup_count: usize,
    pub dynamic_object_unbound_caster_count: usize,
}

/// Bounded represented action for C++ `Map::AddFarSpellCallback` / `_farSpellCallbacks`.
///
/// C++ anchors:
/// - `Map.cpp:2514-2517` enqueues a heap-owned `FarSpellCallback`.
/// - `Map.cpp:2519-2530` drains FIFO callbacks at the start of `Map::DelayedUpdate`
///   and executes each callback before `RemoveAllObjectsInRemoveList()`.
///
/// Rust intentionally represents only closed map-owned actions. This is not a real
/// Spell/FarSpellCallback implementation: no arbitrary closures, Spell/Aura runtime,
/// caster lookup, ObjectAccessor, session fanout, packets, scripts, or AI callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepresentedFarSpellCallbackActionLikeCpp {
    /// Records execution evidence only; useful for FIFO/order tests without mutation.
    RecordExecution,
    /// Represented map mutation: callback queues an object for same-tick remove-list
    /// drain by delegating to `Map::AddObjectToRemoveList` semantics.
    QueueObjectRemove { guid: ObjectGuid },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedFarSpellCallbackLikeCpp {
    pub id: u64,
    pub action: RepresentedFarSpellCallbackActionLikeCpp,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FarSpellCallbackDrainSummaryLikeCpp {
    pub queued_before: usize,
    pub processed: usize,
    pub record_only: usize,
    pub remove_queue_attempted: usize,
    pub remove_queued: usize,
    pub remove_missing_or_stale: usize,
    pub remove_duplicates: usize,
    pub unsupported_remove_kinds: usize,
    pub queued_after: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DespawnAllBySpawnIdOutcomeLikeCpp {
    pub object_type: SpawnObjectType,
    pub spawn_id: SpawnId,
    /// Number of live objects snapshotted from the by-spawn store and queued via
    /// `AddObjectToRemoveList`; physical deletion is deferred to
    /// `remove_all_objects_in_remove_list_like_cpp`.
    pub queued: usize,
    /// Legacy compatibility counter retained for callers from the pre-#419 seam.
    /// It is no longer incremented by `despawn_all_by_spawn_id_like_cpp`; use
    /// `queued` for C++ `Map::DespawnAll` parity and drain the map remove-list for
    /// physical removal.
    pub removed: usize,
    pub duplicates: usize,
    pub stale_index_entries: usize,
    pub remove_errors: usize,
    pub unsupported_live_despawn_type: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SpawnGroupDespawnOutcomeLikeCpp {
    pub group_id: u32,
    pub blocked_missing_group: usize,
    pub blocked_system_group: usize,
    pub metadata_entries: usize,
    pub respawn_timers_removed: usize,
    pub respawn_timers_missing: usize,
    pub respawn_timer_unsupported_types: usize,
    pub objects_removed: usize,
    pub stale_index_entries: usize,
    pub remove_errors: usize,
    pub unsupported_live_despawn_types: usize,
    pub applied_inactive_change: Option<SpawnGroupActiveChange>,
}

impl SpawnGroupDespawnOutcomeLikeCpp {
    pub const fn blocked_missing_group(group_id: u32) -> Self {
        Self {
            group_id,
            blocked_missing_group: 1,
            blocked_system_group: 0,
            metadata_entries: 0,
            respawn_timers_removed: 0,
            respawn_timers_missing: 0,
            respawn_timer_unsupported_types: 0,
            objects_removed: 0,
            stale_index_entries: 0,
            remove_errors: 0,
            unsupported_live_despawn_types: 0,
            applied_inactive_change: None,
        }
    }

    pub const fn blocked_system_group(group_id: u32) -> Self {
        Self {
            group_id,
            blocked_missing_group: 0,
            blocked_system_group: 1,
            metadata_entries: 0,
            respawn_timers_removed: 0,
            respawn_timers_missing: 0,
            respawn_timer_unsupported_types: 0,
            objects_removed: 0,
            stale_index_entries: 0,
            remove_errors: 0,
            unsupported_live_despawn_types: 0,
            applied_inactive_change: None,
        }
    }

    pub const fn executed(group_id: u32) -> Self {
        Self {
            group_id,
            blocked_missing_group: 0,
            blocked_system_group: 0,
            metadata_entries: 0,
            respawn_timers_removed: 0,
            respawn_timers_missing: 0,
            respawn_timer_unsupported_types: 0,
            objects_removed: 0,
            stale_index_entries: 0,
            remove_errors: 0,
            unsupported_live_despawn_types: 0,
            applied_inactive_change: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnGroupSpawnLoadPlanLikeCpp {
    pub object_type: SpawnObjectType,
    pub spawn_id: SpawnId,
    pub force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolSpawnActionLoadPlanLikeCpp {
    pub object_type: SpawnObjectType,
    pub spawn_id: SpawnId,
    pub respawn: bool,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct SpawnGroupSpawnOutcomeLikeCpp {
    pub group_id: u32,
    pub blocked_missing_group: usize,
    pub blocked_system_group: usize,
    pub metadata_entries: usize,
    pub stale_index_entries: usize,
    pub respawn_timers_removed: usize,
    pub respawn_timers_missing: usize,
    pub skipped_respawn_timer_active: usize,
    pub skipped_live_object_active: usize,
    /// Spawn metadata entries skipped at the C++ `GetRespawnMapForType(...) == nullptr`
    /// guard before timers, TypeHasData/live checks, difficulty, grid, or loader planning.
    pub skipped_no_respawn_map: usize,
    pub skipped_difficulty_mismatch: usize,
    pub skipped_unloaded_grid: usize,
    /// Loaded-grid Creature/GameObject `SpawnGroupSpawn` entries whose explicit
    /// caller-supplied DB/template loader returned typed records and whose
    /// primary record was accepted by map-owned `AddToMap`.
    pub executed_loaded_grid_spawns: usize,
    /// Loaded-grid Creature/GameObject `SpawnGroupSpawn` entries whose C++
    /// `LoadFromDB` attempt is represented by a caller loader returning `None`.
    /// Compatibility wrappers still also increment the legacy type-specific
    /// blocked counters below.
    pub blocked_loaded_grid_spawn_loads: usize,
    /// Loaded-grid Creature/GameObject `SpawnGroupSpawn` entries whose loader
    /// returned records, but the primary `AddToMap` insertion was rejected.
    pub blocked_loaded_grid_spawn_add_to_map: usize,
    pub blocked_loaded_grid_creature_loads: usize,
    pub blocked_loaded_grid_gameobject_loads: usize,
    pub unsupported_spawn_types: usize,
    pub load_plans: Vec<SpawnGroupSpawnLoadPlanLikeCpp>,
    pub loaded_grid_primary_records: Vec<MapObjectRecord>,
    pub applied_active_change: Option<SpawnGroupActiveChange>,
}

impl SpawnGroupSpawnOutcomeLikeCpp {
    pub fn blocked_missing_group(group_id: u32) -> Self {
        Self {
            group_id,
            blocked_missing_group: 1,
            ..Self::default()
        }
    }

    pub fn blocked_system_group(group_id: u32) -> Self {
        Self {
            group_id,
            blocked_system_group: 1,
            ..Self::default()
        }
    }

    pub fn executed(group_id: u32) -> Self {
        Self {
            group_id,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpawnGroupConditionUpdateOutcomeLikeCpp {
    pub group_id: u32,
    pub action: SpawnGroupConditionActionLikeCpp,
    pub applied_change: Option<SpawnGroupActiveChange>,
    pub despawn_outcome: Option<SpawnGroupDespawnOutcomeLikeCpp>,
    pub spawn_outcome: Option<SpawnGroupSpawnOutcomeLikeCpp>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedGridRespawnRecordsLikeCpp {
    pub pre_add_records: Vec<MapObjectRecord>,
    pub primary_record: MapObjectRecord,
}

impl LoadedGridRespawnRecordsLikeCpp {
    pub fn primary_only(primary_record: MapObjectRecord) -> Self {
        Self {
            pre_add_records: Vec::new(),
            primary_record,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct LoadedGridAreaTriggerRecordsSummaryLikeCpp {
    pub grid_not_loaded: bool,
    pub metadata_entries: usize,
    pub skipped_already_loaded: usize,
    pub skipped_should_not_spawn: usize,
    pub stale_index_entries: usize,
    pub skipped_difficulty_mismatch: usize,
    pub load_record_missing: usize,
    pub pre_add_records_added: usize,
    pub loaded_grid_primary_records: Vec<MapObjectRecord>,
    pub add_to_map_errors: usize,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ProcessRespawnsSafeSideEffectsSummaryLikeCpp {
    pub deleted_inactive_spawn_group: usize,
    pub deleted_live_object_blocker: usize,
    pub rescheduled_linked_respawns: Vec<RespawnInfoLikeCpp>,
    pub processed_pool_timers: usize,
    /// C++ `DoRespawn` removes the timer before calling into `DoRespawn`; when
    /// the target grid is unloaded, `DoRespawn` returns immediately and grid
    /// load can create the object later because no respawn timer remains.
    pub processed_unloaded_grid_respawns: usize,
    pub pool_update_plans: Vec<PoolTypedSpawnPlanLikeCpp>,
    pub pool_objects_removed: usize,
    pub pool_respawn_timers_removed: usize,
    pub pool_respawn_timers_missing: usize,
    pub pool_stale_index_entries: usize,
    pub pool_remove_errors: usize,
    pub pool_spawn_actions_skipped_unloaded_grid: usize,
    pub pool_spawn_actions_blocked_loaded_grid: usize,
    pub pool_spawn_action_load_plans: Vec<PoolSpawnActionLoadPlanLikeCpp>,
    pub pool_spawn_actions_missing_spawn_data: usize,
    pub pool_unsupported_action_kind: usize,
    pub blocked_pool_plan_errors: Vec<PoolMgrPlanErrorLikeCpp>,
    pub blocked_missing_spawn_data: usize,
    /// Loaded-grid `DoRespawn` timers and pooled `Spawn1Object`/`ReSpawn1Object`
    /// actions whose caller-supplied typed `MapObjectRecord` was successfully
    /// loaded and inserted through `AddToMap`. This is only the map-owned
    /// execution seam; DB/template resolution stays with the caller-provided
    /// loader.
    pub executed_loaded_grid_respawns: usize,
    /// Loaded-grid `DoRespawn` timers that stay queued, plus pooled
    /// `Spawn1Object`/`ReSpawn1Object` loaded-grid actions that stay represented
    /// as blocked load-plan evidence, because the explicit caller loader did not
    /// return a typed DB-backed record.
    pub blocked_loaded_grid_respawn_loads: usize,
    /// Loaded-grid `DoRespawn` timers and pooled `Spawn1Object`/`ReSpawn1Object`
    /// actions whose loader returned a record, after which C++ has already
    /// popped/erased the timer or mutated pool state before `AddToMap`; the timer
    /// therefore stays removed and pool state is not reverted even when Rust
    /// `AddToMap` rejects it.
    pub blocked_loaded_grid_respawn_add_to_map: usize,
    pub loaded_grid_primary_records: Vec<MapObjectRecord>,
    /// Legacy compatibility counter for the pre-#390 seam where any pooled timer
    /// blocked `ProcessRespawns`. New pooled-timer planner errors are reported in
    /// `blocked_pool_plan_errors`; successful pooled timers increment
    /// `processed_pool_timers` and remove the map-owned respawn timer.
    pub blocked_pool_runtime: usize,
    pub blocked_do_respawn_runtime: usize,
    pub blocked_linked_respawn_non_future: usize,
    pub blocked_unsupported_spawn_type: usize,
}

pub type ProcessRespawnsDeleteOnlySummaryLikeCpp = ProcessRespawnsSafeSideEffectsSummaryLikeCpp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRespawnLiveObjectGuardOutcomeLikeCpp {
    Allowed,
    AliveCreatureBlocksRespawn,
    GameObjectBlocksRespawn,
    MissingSpawnData,
    UnsupportedSpawnType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRespawnLinkedRespawnGuardOutcomeLikeCpp {
    Allowed,
    LinkedInfinite,
    LinkedSelfNeverRespawn,
    LinkedDelayed,
    UnsupportedSpawnType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRespawnCompositeOutcomeLikeCpp {
    Allowed,
    InactiveSpawnGroupDeletedTimer,
    AliveCreatureBlocksRespawn,
    GameObjectBlocksRespawn,
    LinkedInfinite,
    LinkedSelfNeverRespawn,
    LinkedDelayed,
    MissingSpawnData,
    UnsupportedSpawnType,
}

impl SpawnGroupConditionActionLikeCpp {
    pub const fn spawn_group_spawn_default() -> Self {
        Self::Spawn {
            ignore_respawn: false,
            force: false,
        }
    }

    pub const fn condition_failure_despawn() -> Self {
        Self::Despawn {
            delete_respawn_times: true,
        }
    }
}

/// Rust equivalent of C++ `Map::ApplyDynamicModeRespawnScaling`.
///
/// C++ anchors:
/// - `GameObject.cpp:1665-1672` calls this before persisting GO respawn time.
/// - `Map.cpp:2242-2284` contains the dynamic respawn guards and formula.
/// - `Map.h:657-660` declares the map helper.
///
/// This helper is pure because RustyCore does not yet own the canonical map
/// spawn-metadata and zone-player-count stores needed by a `Map` method. Future
/// GameObject runtime wiring must pass canonical metadata/counts into this
/// function; this function must not read or mutate session-local fallback state.
pub fn apply_dynamic_mode_respawn_scaling_like_cpp(
    respawn_delay_secs: u32,
    context: DynamicRespawnScalingContext,
) -> DynamicRespawnScalingOutcome {
    if context.mode == 0 {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::DynamicModeDisabled,
        );
    }

    if context.mode != 1 {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::UnsupportedMode,
        );
    }

    if context.is_battleground_or_arena {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::BattlegroundOrArena,
        );
    }

    let Some(spawn_type) = context.spawn_type else {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::UnsupportedSpawnType,
        );
    };

    if !matches!(
        spawn_type,
        SpawnObjectType::Creature | SpawnObjectType::GameObject
    ) {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::UnsupportedSpawnType,
        );
    }

    if !context.spawn_metadata_present {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::MissingSpawnMetadata,
        );
    }

    let Some(spawn_group_flags) = context.spawn_group_flags else {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::MissingSpawnMetadata,
        );
    };

    if !spawn_group_flags.contains(SpawnGroupFlags::DYNAMIC_SPAWN_RATE) {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::MissingDynamicSpawnRateFlag,
        );
    }

    let Some(player_count) = context.zone_player_count else {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::MissingZonePlayerCount,
        );
    };

    if player_count == 0 {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::ZeroZonePlayers,
        );
    }

    let (rate, time_minimum) = match spawn_type {
        SpawnObjectType::Creature => (
            context.config.creature_rate,
            context.config.creature_minimum_secs,
        ),
        SpawnObjectType::GameObject => (
            context.config.gameobject_rate,
            context.config.gameobject_minimum_secs,
        ),
        SpawnObjectType::AreaTrigger => {
            return DynamicRespawnScalingOutcome::unchanged(
                respawn_delay_secs,
                DynamicRespawnScalingNoopReason::UnsupportedSpawnType,
            );
        }
    };

    let adjust_factor = rate / f64::from(player_count);
    if adjust_factor >= 1.0 {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::AdjustFactorAtLeastOne,
        );
    }

    if respawn_delay_secs <= time_minimum {
        return DynamicRespawnScalingOutcome::unchanged(
            respawn_delay_secs,
            DynamicRespawnScalingNoopReason::DelayAtOrBelowMinimum,
        );
    }

    let scaled = (f64::from(respawn_delay_secs) * adjust_factor).ceil() as u32;
    DynamicRespawnScalingOutcome::scaled(scaled.max(time_minimum))
}
