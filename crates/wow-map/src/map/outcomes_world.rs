use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveObjectKind {
    Player,
    NonPlayer,
}

/// C++ `GOSummonType` (`ObjectDefines.h:81-85`) is intentionally separate
/// from creature temporary summon types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GameObjectSummonTypeLikeCpp {
    TimedOrCorpseDespawn = 0,
    TimedDespawn = 1,
}

impl From<AccessorObjectKind> for ActiveObjectKind {
    fn from(kind: AccessorObjectKind) -> Self {
        match kind {
            AccessorObjectKind::Player => Self::Player,
            _ => Self::NonPlayer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapGuidSequenceErrorLikeCpp {
    /// Mirrors the C++ `static_assert` in `Map::GenerateLowGuid<high>` /
    /// `Map::GetMaxLowGuid<high>` (`Map.h:514-526`) without panicking for
    /// runtime-selected Rust `HighGuid` values.
    UnsupportedSequenceSource { high: HighGuid },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicRespawnScalingConfig {
    pub creature_rate: f64,
    pub creature_minimum_secs: u32,
    pub gameobject_rate: f64,
    pub gameobject_minimum_secs: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicRespawnScalingNoopReason {
    DynamicModeDisabled,
    UnsupportedMode,
    BattlegroundOrArena,
    UnsupportedSpawnType,
    MissingSpawnMetadata,
    MissingDynamicSpawnRateFlag,
    MissingZonePlayerCount,
    ZeroZonePlayers,
    AdjustFactorAtLeastOne,
    DelayAtOrBelowMinimum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnedPoolDataErrorLikeCpp {
    /// C++ `SpawnedPoolData::IsSpawnedObject(SpawnObjectType, ...)` aborts for
    /// non Creature/GameObject types (`PoolMgr.cpp:66-77`). Rust returns a typed
    /// error at the seam instead of treating AreaTrigger as pooled/spawned.
    UnsupportedSpawnObjectType(SpawnObjectType),
}

/// Map-owned parity seam for C++ `SpawnedPoolData` (`PoolMgr.h:51-83`).
///
/// This is only the map-local state shape and helpers used by C++
/// `Map::_poolData` / `Map::GetPoolData()`. It does not implement real
/// `PoolMgr::SpawnPool`, `DespawnPool`, RNG/chance, entity creation,
/// AddToMap/RemoveFromMap, DB persistence/delete, or grid/session fanout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpawnedPoolDataLikeCpp {
    spawned_creatures: HashSet<SpawnId>,
    spawned_gameobjects: HashSet<SpawnId>,
    spawned_pools: HashMap<u32, u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MapUpdateMetricsSummaryLikeCpp {
    pub creature_count: usize,
    pub gameobject_count: usize,
    pub map_id: u32,
    pub instance_id: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GridStatesUpdateSummaryLikeCpp {
    pub diff_ms: u32,
    pub visited: usize,
    pub updated: usize,
    pub unloaded: usize,
    pub missing_after_snapshot: usize,
    pub skipped_invalid: usize,
    pub active_to_idle: usize,
    pub idle_to_removal: usize,
    pub removal_unloaded: usize,
    pub removal_deferred_or_reset: usize,
    pub skipped_battleground_or_arena: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameEventChangeEquipOrModelLiveOutcomeLikeCpp {
    pub spawn_id: SpawnId,
    pub indexed_guids: usize,
    pub live_creatures_mutated: usize,
    pub stale_index_or_wrong_kind: usize,
    pub equipment_changed: usize,
    pub display_changed: usize,
    pub model_validation_unavailable: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameEventNpcFlagValuesUpdateLikeCpp {
    pub guid: ObjectGuid,
    pub map_id: u32,
    pub values_update: UnitValuesUpdate,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GameEventNpcFlagLiveOutcomeLikeCpp {
    pub spawn_id: SpawnId,
    pub indexed_guids: usize,
    pub live_creatures_mutated: usize,
    pub stale_index_or_wrong_kind: usize,
    pub npc_flags_low_applied: usize,
    pub npc_flags2_applied: usize,
    pub values_updates: Vec<GameEventNpcFlagValuesUpdateLikeCpp>,
}

/// Represented key for the map-owned C++ `_dynamicTree` model-registration seam.
///
/// C++ `DynamicMapTree` stores `GameObjectModel` object references/pointers. Rust does
/// not model real `GameObjectModel` or collision geometry in this bounded slice, so
/// the deterministic stand-in key is the owning object GUID. Duplicate insertion is
/// guarded as a no-op to avoid count drift; this is intentionally safer than raw
/// pointer duplicate behavior and is not a claim of exact model object identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RepresentedGameObjectModelKeyLikeCpp {
    pub owner_guid: ObjectGuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicMapTreeModelMutationStatusLikeCpp {
    Inserted,
    AlreadyPresent,
    Removed,
    Missing,
}

/// Represented result for C++ `DynamicMapTree::{insert,remove}` via Map facades.
///
/// Anchors: `DynamicTree.cpp:72-82,115-127`, `Map.h:457-460`.
/// Real `GameObjectModel`, RegularGrid/BIH, LOS/intersection/height,
/// AddToWorld/RemoveFromWorld wiring, transport delayed-add, `GO_FLAG_MAP_OBJECT`,
/// collision enable/disable, ObjectAccessor/session/fanout/scripts/AI/DB remain out
/// of scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicMapTreeModelMutationOutcomeLikeCpp {
    pub key: RepresentedGameObjectModelKeyLikeCpp,
    pub status: DynamicMapTreeModelMutationStatusLikeCpp,
    pub model_count_before: usize,
    pub model_count_after: usize,
    pub unbalanced_before: u32,
    pub unbalanced_after: u32,
}

/// Represented map-owned evidence for C++ `GameEventMgr::RunSmartAIScripts`.
///
/// Anchor: `GameEventMgr.cpp:1618-1655`. The C++ worker visits every map and
/// dispatches only exact in-world Creature/GameObject AI callbacks. Rust does
/// not model SmartAI/`ProcessEventsFor` here; this summary only counts exact
/// typed `Map::entity_world` candidates and marks dispatch as unrepresented.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GameEventSmartAiScriptCandidateSummaryLikeCpp {
    pub maps_visited: usize,
    pub in_world_creature_candidates: usize,
    pub in_world_gameobject_candidates: usize,
    pub creature_ai_enabled_unrepresented: usize,
    pub script_dispatch_unrepresented: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameObjectUpdateModelStatusLikeCpp {
    Updated,
    MissingGameObject,
    WrongKind,
    NotInWorld,
}

/// Represented map-owned result for C++ `GameObject::UpdateModel()`.
///
/// C++ anchor: `GameObject.cpp:3867-3880`. This helper operates only on the
/// canonical `Map::entity_world` exact typed GameObject record, consumes explicit
/// caller-provided `CreateModel()` evidence, and mutates only represented local
/// model/flag/collision evidence plus the map-owned represented DynamicMapTree
/// key set. It does not infer from display/template/DB and does not call
/// `EnableCollision()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameObjectUpdateModelOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub status: GameObjectUpdateModelStatusLikeCpp,
    pub old_model_present: bool,
    pub old_model_registered: bool,
    pub old_model_remove: Option<DynamicMapTreeModelMutationOutcomeLikeCpp>,
    pub new_has_model: bool,
    pub new_is_map_object: bool,
    pub new_model_insert: Option<DynamicMapTreeModelMutationOutcomeLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameObjectSetDisplayIdStatusLikeCpp {
    Updated,
    MissingGameObject,
    WrongKind,
}

/// Represented map-owned result for C++ `GameObject::SetDisplayId(uint32)`.
///
/// C++ anchor: `GameObject.cpp:3817-3820`. This preserves statement order over
/// canonical exact typed `Map::entity_world` GameObject records: write
/// `GameObjectData::DisplayID` first, then call represented `UpdateModel()`.
/// The model creation evidence remains caller-provided and is never inferred
/// from display/template/DB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameObjectSetDisplayIdOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub status: GameObjectSetDisplayIdStatusLikeCpp,
    pub previous_display_id: Option<i32>,
    pub new_display_id: Option<i32>,
    pub update_model: Option<GameObjectUpdateModelOutcomeLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameObjectSetGoStateStatusLikeCpp {
    Updated,
    MissingGameObject,
    WrongKind,
}

/// Represented map-owned result for C++ `GameObject::SetGoState(GOState)`.
///
/// C++ anchor: `GameObject.cpp:3771-3793`. This preserves statement order over
/// canonical exact typed `Map::entity_world` GameObject records: capture old state,
/// write `GameObjectData::State`, then run only the represented `m_model &&
/// !IsTransport() && IsInWorld()` collision branch. AI/type implementation hooks,
/// real `GameObjectModel`, BIH/LOS, ObjectAccessor/session fanout, scripts and DB
/// inference remain out of scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameObjectSetGoStateOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub status: GameObjectSetGoStateStatusLikeCpp,
    pub previous_state: Option<i8>,
    pub new_state: Option<i8>,
    pub represented_model_present: bool,
    pub transport_type: bool,
    pub in_world_for_collision_branch: Option<bool>,
    pub collision_enable: Option<GameObjectCollisionEnableOutcomeLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameObjectSetLootStateStatusLikeCpp {
    Updated,
    MissingGameObject,
    WrongKind,
}

/// Represented map-owned result for C++ `GameObject::SetLootState(LootState, Unit*)`.
///
/// C++ anchor: `GameObject.cpp:3683-3709`. This preserves statement order over
/// canonical exact typed `Map::entity_world` GameObject records: write local loot
/// state/unit GUID first, expose the unimplemented AI hook as evidence, then
/// represent only explicit-caller-evidence restock and represented `m_model` collision.
/// It does not execute real AI, infer `Loot::IsChanged()`, create real
/// `GameObjectModel`/BIH geometry, fan out ObjectAccessor/session/script/DB effects, or
/// resolve a real `Unit*` from the supplied GUID evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameObjectSetLootStateOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub status: GameObjectSetLootStateStatusLikeCpp,
    pub previous_loot_state: Option<LootState>,
    pub new_loot_state: Option<LootState>,
    pub previous_loot_state_unit_guid: Option<ObjectGuid>,
    pub new_loot_state_unit_guid: Option<ObjectGuid>,
    pub previous_restock_time: Option<i64>,
    pub new_restock_time: Option<i64>,
    pub ai_on_loot_state_changed_not_represented: bool,
    pub restock_armed: bool,
    pub represented_model_present: bool,
    pub door_type_early_return: bool,
    pub collision_enable: Option<GameObjectCollisionEnableOutcomeLikeCpp>,
}

/// Represented result for C++ `DynamicMapTree::update(t_diff)`.
///
/// Anchors: `Map.cpp:666-668`, `DynamicTree.cpp:34-38,66-101,115-138`.
/// This exposes only the map-owned model-key registration, timer and unbalanced
/// seam. It does not claim real `GameObjectModel`, RegularGrid/BIH balance,
/// LOS/intersection/height, AddToWorld/RemoveFromWorld registration,
/// ObjectAccessor/session/fanout, DB, scripts, AI, or collision runtime parity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DynamicMapTreeUpdateSummaryLikeCpp {
    pub diff_ms: u32,
    pub empty: bool,
    pub timer_before_ms: u32,
    pub timer_after_ms: u32,
    pub timer_passed: bool,
    pub timer_reset_to_ms: Option<u32>,
    pub unbalanced_before: u32,
    pub balanced: bool,
    pub unbalanced_after: u32,
}

impl SpawnedPoolDataLikeCpp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_spawned_objects_like_cpp(&self, pool_id: u32) -> u32 {
        self.spawned_pools.get(&pool_id).copied().unwrap_or(0)
    }

    pub fn is_spawned_creature_like_cpp(&self, spawn_id: SpawnId) -> bool {
        self.spawned_creatures.contains(&spawn_id)
    }

    pub fn is_spawned_gameobject_like_cpp(&self, spawn_id: SpawnId) -> bool {
        self.spawned_gameobjects.contains(&spawn_id)
    }

    pub fn is_spawned_pool_like_cpp(&self, sub_pool_id: u32) -> bool {
        self.spawned_pools.contains_key(&sub_pool_id)
    }

    pub fn is_spawned_object_like_cpp(
        &self,
        object_type: SpawnObjectType,
        spawn_id: SpawnId,
    ) -> Result<bool, SpawnedPoolDataErrorLikeCpp> {
        match object_type {
            SpawnObjectType::Creature => Ok(self.is_spawned_creature_like_cpp(spawn_id)),
            SpawnObjectType::GameObject => Ok(self.is_spawned_gameobject_like_cpp(spawn_id)),
            SpawnObjectType::AreaTrigger => Err(
                SpawnedPoolDataErrorLikeCpp::UnsupportedSpawnObjectType(object_type),
            ),
        }
    }

    pub fn add_spawn_like_cpp(
        &mut self,
        object_type: SpawnObjectType,
        spawn_id: SpawnId,
        pool_id: u32,
    ) -> Result<(), SpawnedPoolDataErrorLikeCpp> {
        match object_type {
            SpawnObjectType::Creature => {
                self.spawned_creatures.insert(spawn_id);
                *self.spawned_pools.entry(pool_id).or_insert(0) += 1;
                Ok(())
            }
            SpawnObjectType::GameObject => {
                self.spawned_gameobjects.insert(spawn_id);
                *self.spawned_pools.entry(pool_id).or_insert(0) += 1;
                Ok(())
            }
            SpawnObjectType::AreaTrigger => Err(
                SpawnedPoolDataErrorLikeCpp::UnsupportedSpawnObjectType(object_type),
            ),
        }
    }

    pub fn remove_spawn_like_cpp(
        &mut self,
        object_type: SpawnObjectType,
        spawn_id: SpawnId,
        pool_id: u32,
    ) -> Result<(), SpawnedPoolDataErrorLikeCpp> {
        match object_type {
            SpawnObjectType::Creature => {
                self.spawned_creatures.remove(&spawn_id);
                decrement_pool_counter_like_cpp(&mut self.spawned_pools, pool_id);
                Ok(())
            }
            SpawnObjectType::GameObject => {
                self.spawned_gameobjects.remove(&spawn_id);
                decrement_pool_counter_like_cpp(&mut self.spawned_pools, pool_id);
                Ok(())
            }
            SpawnObjectType::AreaTrigger => Err(
                SpawnedPoolDataErrorLikeCpp::UnsupportedSpawnObjectType(object_type),
            ),
        }
    }

    pub fn add_pool_spawn_like_cpp(&mut self, sub_pool_id: u32, pool_id: u32) {
        self.spawned_pools.insert(sub_pool_id, 0);
        *self.spawned_pools.entry(pool_id).or_insert(0) += 1;
    }

    pub fn remove_pool_spawn_like_cpp(&mut self, sub_pool_id: u32, pool_id: u32) {
        self.spawned_pools.remove(&sub_pool_id);
        decrement_pool_counter_like_cpp(&mut self.spawned_pools, pool_id);
    }

    pub fn spawned_objects_like_cpp(&self) -> Vec<(SpawnObjectType, SpawnId)> {
        let mut spawned = self
            .spawned_creatures
            .iter()
            .copied()
            .map(|spawn_id| (SpawnObjectType::Creature, spawn_id))
            .chain(
                self.spawned_gameobjects
                    .iter()
                    .copied()
                    .map(|spawn_id| (SpawnObjectType::GameObject, spawn_id)),
            )
            .collect::<Vec<_>>();
        spawned.sort_unstable();
        spawned
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicRespawnScalingOutcome {
    pub delay_secs: u32,
    pub noop_reason: Option<DynamicRespawnScalingNoopReason>,
}

impl DynamicRespawnScalingOutcome {
    pub const fn unchanged(delay_secs: u32, reason: DynamicRespawnScalingNoopReason) -> Self {
        Self {
            delay_secs,
            noop_reason: Some(reason),
        }
    }

    pub const fn scaled(delay_secs: u32) -> Self {
        Self {
            delay_secs,
            noop_reason: None,
        }
    }

    pub const fn was_scaled(self) -> bool {
        self.noop_reason.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicRespawnScalingContext {
    pub mode: u32,
    pub spawn_type: Option<SpawnObjectType>,
    pub spawn_metadata_present: bool,
    pub spawn_group_flags: Option<SpawnGroupFlags>,
    pub is_battleground_or_arena: bool,
    pub zone_player_count: Option<u32>,
    pub config: DynamicRespawnScalingConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnGroupConditionActionLikeCpp {
    Noop,
    Spawn { ignore_respawn: bool, force: bool },
    Despawn { delete_respawn_times: bool },
    SetInactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddObjectToRemoveListOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub queued: bool,
    pub duplicate: bool,
    pub missing_or_stale: bool,
    pub unsupported_kind: Option<AccessorObjectKind>,
    pub cleanup_before_delete_count: usize,
}

pub type RemoveListOutcomeLikeCpp = AddObjectToRemoveListOutcomeLikeCpp;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PersonalPhaseTrackerUpdateSummaryLikeCpp {
    pub expired_objects: usize,
    pub remove_queued: usize,
    pub missing_or_stale: usize,
    pub unsupported_kinds: usize,
    pub duplicate_queued: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentedZoneDefaultWeatherLikeCpp {
    update_call_diffs_ms: Vec<u32>,
    next_update_returns_alive: bool,
}

impl Default for RepresentedZoneDefaultWeatherLikeCpp {
    fn default() -> Self {
        Self {
            update_call_diffs_ms: Vec::new(),
            next_update_returns_alive: true,
        }
    }
}

impl RepresentedZoneDefaultWeatherLikeCpp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update_call_diffs_ms(&self) -> &[u32] {
        &self.update_call_diffs_ms
    }

    pub const fn next_update_returns_alive(&self) -> bool {
        self.next_update_returns_alive
    }

    pub fn set_next_update_returns_alive(&mut self, alive: bool) {
        self.next_update_returns_alive = alive;
    }

    pub(super) fn update_like_cpp(&mut self, diff_ms: u32) -> bool {
        self.update_call_diffs_ms.push(diff_ms);
        let alive = self.next_update_returns_alive;
        self.next_update_returns_alive = true;
        alive
    }
}

/// Represented durable subset of C++ `ZoneDynamicInfo` (`Map.cpp:72-73`).
///
/// `DefaultWeather` is map-owned and optional like the C++ unique pointer. This
/// does not represent WeatherMgr creation, DB weather data, player counts,
/// packet fanout, script callbacks, regeneration, or zone messaging.
#[derive(Debug, Clone, PartialEq)]
pub struct RepresentedZoneDynamicInfoLikeCpp {
    pub default_weather: Option<RepresentedZoneDefaultWeatherLikeCpp>,
    pub weather_id: u32,
    pub intensity: f32,
}

impl Default for RepresentedZoneDynamicInfoLikeCpp {
    fn default() -> Self {
        Self {
            default_weather: None,
            weather_id: 0,
            intensity: 0.0,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WeatherUpdateSummaryLikeCpp {
    pub interval_ms: u32,
    pub timer_current_before: u32,
    pub timer_current_after_update: u32,
    pub timer_current_after_reset: u32,
    pub timer_passed: bool,
    pub zones_seen: usize,
    pub zones_without_default_weather: usize,
    pub default_weather_updated: usize,
    pub default_weather_removed: usize,
    pub weather_update_call_diff_ms: Option<u32>,
    pub script_update_regeneration_fanout_not_represented: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedScriptScheduleActionLikeCpp {
    pub source_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub owner_guid: ObjectGuid,
    /// Opaque represented command/script identifier only. This is not a real
    /// `ScriptInfo` pointer and must not trigger command side effects.
    pub command_id: u32,
    pub due_time_secs: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScriptScheduleProcessSummaryLikeCpp {
    pub queued_before: usize,
    pub processed: usize,
    pub remaining: usize,
    pub represented_decrease_count: usize,
    pub lock_entered: bool,
    pub empty_noop: bool,
    pub processed_actions: Vec<RepresentedScriptScheduleActionLikeCpp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptScheduleStartOutcomeLikeCpp {
    pub scheduled: RepresentedScriptScheduleActionLikeCpp,
    pub represented_increase_count: usize,
    pub remaining_after_schedule: usize,
    pub immediate_process: Option<ScriptScheduleProcessSummaryLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddObjectToSwitchListStatusLikeCpp {
    Queued,
    CancelledOppositeToggle,
    DuplicateSameDirectionAbort,
    MissingOrStale,
    IgnoredNonUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddObjectToSwitchListOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub on: bool,
    pub status: AddObjectToSwitchListStatusLikeCpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetWorldObjectStatusLikeCpp {
    MissingOrStale,
    NotInWorld,
    Delegated(AddObjectToSwitchListStatusLikeCpp),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetWorldObjectOutcomeLikeCpp {
    pub guid: ObjectGuid,
    pub on: bool,
    pub status: SetWorldObjectStatusLikeCpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSetViewpointStatusLikeCpp {
    Applied,
    Removed,
    MissingPlayer,
    MissingTarget,
    TargetNotUnit,
    TargetNotDynamicObject,
    TargetIsVehicleBase,
    AlreadyHasViewpoint,
    ViewpointMismatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSetViewpointOutcomeLikeCpp {
    pub player_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub apply: bool,
    pub status: PlayerSetViewpointStatusLikeCpp,
    pub set_world_object: Option<SetWorldObjectOutcomeLikeCpp>,
    pub update_visibility_requested: bool,
    pub set_seer_requested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicObjectCasterViewpointStatusLikeCpp {
    CasterPlayerResolved,
    MissingDynamicObject,
    MissingCaster,
    CasterNotPlayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicObjectCasterViewpointOutcomeLikeCpp {
    pub player_guid: ObjectGuid,
    pub dynamic_object_guid: ObjectGuid,
    pub apply: bool,
    pub status: DynamicObjectCasterViewpointStatusLikeCpp,
    pub player_set_viewpoint: PlayerSetViewpointOutcomeLikeCpp,
    pub dynamic_object_viewpoint_toggled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerRemoveFromWorldViewpointCleanupStatusLikeCpp {
    RemovedUnitViewpoint,
    RemovedDynamicObjectViewpoint,
    RemovedPlayerViewpoint,
    MissingTarget,
    TargetNotInWorld,
    TargetNotSeer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerRemoveFromWorldViewpointCleanupOutcomeLikeCpp {
    pub player_guid: ObjectGuid,
    pub viewpoint_guid: ObjectGuid,
    pub status: PlayerRemoveFromWorldViewpointCleanupStatusLikeCpp,
    pub player_set_viewpoint: Option<PlayerSetViewpointOutcomeLikeCpp>,
    pub dynamic_object_caster_viewpoint: Option<DynamicObjectCasterViewpointOutcomeLikeCpp>,
    pub update_visibility_requested: bool,
    pub set_seer_requested: bool,
    pub object_accessor_fanout_represented: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicObjectUpdateStatusLikeCpp {
    Updated,
    ExpiredRemoveQueued,
    MissingDynamicObject,
    NotDynamicObject,
    NotInWorld,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicObjectUpdateOutcomeLikeCpp {
    pub dynamic_object_guid: ObjectGuid,
    pub elapsed_ms: u32,
    pub status: DynamicObjectUpdateStatusLikeCpp,
    pub duration_before_ms: Option<i32>,
    pub duration_after_ms: Option<i32>,
    pub aura_update_owner_calls_before: Option<u32>,
    pub aura_update_owner_calls_after: Option<u32>,
    pub script_update_would_run: bool,
    pub remove_list: Option<AddObjectToRemoveListOutcomeLikeCpp>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DynamicObjectsUpdateSummaryLikeCpp {
    pub visited: usize,
    pub updated: usize,
    pub expired_remove_queued: usize,
    pub missing_or_stale: usize,
    pub not_dynamic_object: usize,
    pub not_in_world: usize,
}
