//! Managed-map lifecycle and updater state definitions, part 2 of 2.
//!
//! Separated from the manager.rs root under #644. Behaviour is preserved.

use std::collections::BTreeSet;

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceResetResultLikeCpp {
    Success,
    NotEmpty { occupant_guids: Vec<ObjectGuid> },
    CannotReset,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceResetMapSnapshotLikeCpp {
    pub incarnation: u64,
    pub difficulty_id: Difficulty,
    pub instance_lock_context: Option<CreateMapInstanceLockContext>,
}

mod tick_and_updater;
pub use self::tick_and_updater::*;

impl MapManager {
    pub fn new(grid_cleanup_delay_ms: u32, map_update_interval_ms: u32) -> Self {
        let mut manager = Self {
            grid_cleanup_delay_ms: MIN_GRID_DELAY_MS,
            maps: BTreeMap::new(),
            instance_script_templates: HashMap::new(),
            timer: IntervalTimer::new(MIN_MAP_UPDATE_DELAY_MS),
            instance_ids: InstanceIdAllocator::new(),
            updater: MapUpdater::default(),
            scheduled_scripts: 0,
            spawn_group_initializer_like_cpp: None,
            player_owners_like_cpp: BTreeMap::new(),
            detached_players_like_cpp: BTreeMap::new(),
            next_player_generation_like_cpp: 1,
            map_incarnations_like_cpp: BTreeMap::new(),
            next_map_incarnation_like_cpp: 1,
            tick_coordination_like_cpp: MapTickCoordinationStateLikeCpp::Idle,
            next_tick_epoch_like_cpp: 1,
            instance_ids_pending_retirement_like_cpp: BTreeMap::new(),
            instance_ids_pending_retirement_submit_like_cpp: BTreeSet::new(),
            last_instance_expiry_updates_like_cpp: Vec::new(),
            pending_instance_map_last_leave_checks_like_cpp: Vec::new(),
            deferred_creature_respawns_like_cpp: BTreeMap::new(),
            record_creature_lifecycle_events_like_cpp: false,
            pending_creature_lifecycle_events_like_cpp: Vec::new(),
        };
        manager.set_grid_cleanup_delay(grid_cleanup_delay_ms);
        manager.set_map_update_interval(map_update_interval_ms);
        manager
    }

    pub fn with_record_creature_lifecycle_events_like_cpp(mut self, enabled: bool) -> Self {
        self.set_record_creature_lifecycle_events_like_cpp(enabled);
        self
    }

    pub fn set_record_creature_lifecycle_events_like_cpp(&mut self, enabled: bool) {
        self.record_creature_lifecycle_events_like_cpp = enabled;
        if !enabled {
            self.pending_creature_lifecycle_events_like_cpp.clear();
        }
        for map in self.maps.values_mut() {
            map.map_mut()
                .set_record_creature_lifecycle_events_like_cpp(enabled);
        }
    }

    pub fn drain_creature_lifecycle_events_like_cpp(
        &mut self,
    ) -> Vec<crate::CreatureModuleEventLikeCpp> {
        if !self.record_creature_lifecycle_events_like_cpp {
            return Vec::new();
        }
        let mut events = std::mem::take(&mut self.pending_creature_lifecycle_events_like_cpp);
        for map in self.maps.values_mut() {
            map.map_mut()
                .drain_creature_lifecycle_events_into_like_cpp(&mut events);
        }
        events
    }

    pub const fn grid_cleanup_delay_ms(&self) -> u32 {
        self.grid_cleanup_delay_ms
    }

    pub fn set_grid_cleanup_delay(&mut self, delay_ms: u32) {
        self.grid_cleanup_delay_ms = delay_ms.max(MIN_GRID_DELAY_MS);
    }

    pub fn set_map_update_interval(&mut self, interval_ms: u32) {
        self.timer.set_interval(interval_ms);
        self.timer.reset();
    }

    /// Install effective `InstanceTemplate` script names before map creation.
    pub fn set_instance_script_templates(&mut self, templates: HashMap<u32, String>) {
        self.instance_script_templates = templates;
    }

    /// Initialize the single map-owned script selected by this map's effective
    /// `InstanceTemplate` registration. Missing maps or registrations are no-ops.
    pub fn initialize_instance_script_for_map(
        &mut self,
        map_id: u32,
        instance_id: u32,
        lock_data: Option<&wow_instances::InstanceLockData>,
    ) -> bool {
        let Some(effective_script_name) = self.instance_script_templates.get(&map_id) else {
            return false;
        };
        let Some(map) = self.maps.get_mut(&MapKey::new(map_id, instance_id)) else {
            return false;
        };
        map.initialize_instance_script_like_cpp(effective_script_name, lock_data)
    }

    pub fn set_spawn_group_initializer_like_cpp(
        &mut self,
        initializer: impl Fn(&mut ManagedMap) + Send + Sync + 'static,
    ) {
        self.spawn_group_initializer_like_cpp = Some(Arc::new(initializer));
    }

    pub fn clear_spawn_group_initializer_like_cpp(&mut self) {
        self.spawn_group_initializer_like_cpp = None;
    }

    pub fn create_world_map(&mut self, map_id: u32, instance_id: u32) -> &mut ManagedMap {
        self.create_map_entry(map_id, instance_id, 0, ManagedMapKind::World)
    }

    pub fn create_map_entry(
        &mut self,
        map_id: u32,
        instance_id: u32,
        difficulty: Difficulty,
        kind: ManagedMapKind,
    ) -> &mut ManagedMap {
        let key = MapKey::new(map_id, instance_id);
        let grid_cleanup_delay_ms = self.grid_cleanup_delay_ms;
        let spawn_group_initializer_like_cpp = self.spawn_group_initializer_like_cpp.clone();
        match self.maps.entry(key) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let mut map = ManagedMap::new(
                    map_id,
                    instance_id,
                    difficulty,
                    i64::from(grid_cleanup_delay_ms),
                    kind,
                );
                map.map_mut().set_record_creature_lifecycle_events_like_cpp(
                    self.record_creature_lifecycle_events_like_cpp,
                );
                if let Some(initializer) = spawn_group_initializer_like_cpp {
                    initializer(&mut map);
                }
                for respawn in self
                    .deferred_creature_respawns_like_cpp
                    .remove(&key)
                    .unwrap_or_default()
                {
                    map.map_mut()
                        .creature_respawn_queue_like_cpp_mut()
                        .push_respawn(respawn);
                }
                if instance_id != 0 && (kind.is_dungeon() || kind.is_battleground_or_arena()) {
                    self.instance_ids.register_instance_id(instance_id);
                }
                let incarnation = self.next_map_incarnation_like_cpp;
                self.next_map_incarnation_like_cpp =
                    self.next_map_incarnation_like_cpp.saturating_add(1);
                self.map_incarnations_like_cpp.insert(key, incarnation);
                entry.insert(map)
            }
        }
    }

    /// R7b-1 (#1263 F6-8D3b-2): hold one deferred creature registration on
    /// the canonical side. With a map instance for `key` it joins that map's
    /// respawn queue now; without one it waits here and joins the queue when
    /// [`Self::create_map_entry`] creates the instance.
    pub fn defer_creature_respawn_like_cpp(
        &mut self,
        key: MapKey,
        respawn: crate::creature_respawn_queue::PendingRespawn,
    ) {
        match self.maps.get_mut(&key) {
            Some(map) => map
                .map_mut()
                .creature_respawn_queue_like_cpp_mut()
                .push_respawn(respawn),
            None => self
                .deferred_creature_respawns_like_cpp
                .entry(key)
                .or_default()
                .push(respawn),
        }
    }

    /// The registrations still waiting for their map instance.
    pub fn deferred_creature_respawn_count_like_cpp(&self, key: MapKey) -> usize {
        self.deferred_creature_respawns_like_cpp
            .get(&key)
            .map_or(0, Vec::len)
    }

    pub fn create_map_decision_like_cpp(
        &mut self,
        entry: Option<CreateMapEntryContext>,
        player: Option<CreateMapPlayerContext>,
        map_difficulty: impl FnOnce(u32, Difficulty) -> Option<CreateMapDifficultyContext>,
        active_instance_lock: Option<CreateMapInstanceLockContext>,
        existing_instance_map: impl FnOnce(u32, u32) -> Option<ExistingInstanceMapContext>,
    ) -> CreateMapDecision {
        let Some(player) = player else {
            return CreateMapDecision::Reject {
                side_effects: Vec::new(),
            };
        };
        let Some(entry) = entry else {
            return CreateMapDecision::Reject {
                side_effects: Vec::new(),
            };
        };

        match entry.kind {
            CreateMapEntryKind::BattlegroundOrArena => {
                let instance_id = player.battleground_id;
                if instance_id == 0 {
                    return CreateMapDecision::Reject {
                        side_effects: Vec::new(),
                    };
                }

                if self
                    .instance_ids_pending_retirement_like_cpp
                    .contains_key(&instance_id)
                {
                    return CreateMapDecision::Reject {
                        side_effects: Vec::new(),
                    };
                }

                let key = MapKey::new(entry.map_id, instance_id);
                if self.find_map(entry.map_id, instance_id).is_some() {
                    return CreateMapDecision::Existing {
                        key,
                        difficulty_id: 0,
                        side_effects: Vec::new(),
                    };
                }

                if !player.has_battleground {
                    return CreateMapDecision::Reject {
                        side_effects: vec![CreateMapSideEffect::TeleportToBattlegroundEntryPoint],
                    };
                }
                CreateMapDecision::Create {
                    key,
                    difficulty_id: 0,
                    kind: ManagedMapKind::Battleground,
                    side_effects: Vec::new(),
                }
            }
            CreateMapEntryKind::Dungeon => {
                let group = player.group;
                let mut difficulty = group
                    .map(|group| group.difficulty_id)
                    .unwrap_or(player.player_difficulty_id);
                let Some(difficulty_context) = map_difficulty(entry.map_id, difficulty) else {
                    return CreateMapDecision::Reject {
                        side_effects: Vec::new(),
                    };
                };
                // C++ `MapManager::CreateMap` (MapManager.cpp:176-177) passes `difficulty`
                // by reference into `DB2Manager::GetDownscaledMapDifficultyData(mapId, difficulty)`,
                // so `CreateInstance` and subsequent lock/map operations use the downscaled
                // `difficulty_context.difficulty_id` rather than the raw player/group preference.
                difficulty = difficulty_context.difficulty_id;

                let owner_guid_counter = group
                    .map(|group| group.recent_instance_owner_guid_counter)
                    .unwrap_or(player.guid_counter);
                let mut side_effects = Vec::new();
                let instance_lock = active_instance_lock;
                let mut instance_id = 0;

                if let Some(lock) = instance_lock {
                    instance_id = lock.instance_id;
                    if !entry.flex_locking {
                        difficulty = lock.difficulty_id;
                    }
                } else {
                    if !difficulty_context.has_reset_schedule {
                        instance_id = group
                            .map(|group| group.recent_instance_id)
                            .unwrap_or(player.player_recent_instance_id);
                    }

                    if instance_id == 0 {
                        let Some(generated) = self.generate_instance_id() else {
                            return CreateMapDecision::Reject {
                                side_effects: Vec::new(),
                            };
                        };
                        instance_id = generated;
                    }

                    if difficulty_context.has_reset_schedule {
                        side_effects.push(CreateMapSideEffect::CreateInstanceLockForNewInstance {
                            owner_guid_counter,
                            instance_id,
                        });
                    }
                }

                // Unschedule-reset dungeons reuse a group's recent instance
                // id directly, without asking the allocator. Keep that path
                // fenced until durable chest-source retirement commits.
                // C++ `MapManager::CreateMap` has the same direct recent-id
                // selection (`MapManager.cpp:190-208`), while this DB fence is
                // RustyCore's additional chest-source lifetime boundary.
                if self
                    .instance_ids_pending_retirement_like_cpp
                    .contains_key(&instance_id)
                {
                    return CreateMapDecision::Reject {
                        side_effects: Vec::new(),
                    };
                }

                let existing = self.find_map(entry.map_id, instance_id).map(|map| {
                    ExistingInstanceMapContext {
                        instance_lock_token: map.instance_lock_token(),
                    }
                });
                let existing =
                    existing.or_else(|| existing_instance_map(entry.map_id, instance_id));

                if !difficulty_context.is_instance_id_bound
                    && let (Some(lock), Some(existing)) = (instance_lock, existing)
                    && existing.instance_lock_token != Some(lock.token)
                {
                    let Some(generated) = self.generate_instance_id() else {
                        return CreateMapDecision::Reject { side_effects };
                    };
                    instance_id = generated;
                    side_effects
                        .push(CreateMapSideEffect::SetInstanceLockInstanceId { instance_id });
                }

                let key = MapKey::new(entry.map_id, instance_id);
                if self.find_map(entry.map_id, instance_id).is_some() {
                    return CreateMapDecision::Existing {
                        key,
                        difficulty_id: difficulty,
                        side_effects,
                    };
                }

                if let Some(group) = group {
                    side_effects.push(CreateMapSideEffect::SetGroupRecentInstance {
                        owner_guid_counter: group.recent_instance_owner_guid_counter,
                        instance_id,
                    });
                } else {
                    side_effects.push(CreateMapSideEffect::SetPlayerRecentInstance { instance_id });
                }

                CreateMapDecision::Create {
                    key,
                    difficulty_id: difficulty,
                    kind: ManagedMapKind::Dungeon {
                        has_reset_schedule: difficulty_context.has_reset_schedule,
                    },
                    side_effects,
                }
            }
            CreateMapEntryKind::Garrison => CreateMapDecision::Create {
                key: MapKey::new(entry.map_id, player.guid_counter as u32),
                difficulty_id: 0,
                kind: ManagedMapKind::World,
                side_effects: Vec::new(),
            },
            CreateMapEntryKind::World => {
                let instance_id = if entry.split_by_faction {
                    player.team_id
                } else {
                    0
                };
                let key = MapKey::new(entry.map_id, instance_id);
                if self.find_map(entry.map_id, instance_id).is_some() {
                    CreateMapDecision::Existing {
                        key,
                        difficulty_id: 0,
                        side_effects: Vec::new(),
                    }
                } else {
                    CreateMapDecision::Create {
                        key,
                        difficulty_id: 0,
                        kind: ManagedMapKind::World,
                        side_effects: Vec::new(),
                    }
                }
            }
        }
    }

    pub fn find_instance_id_for_player_like_cpp(
        &self,
        entry: Option<CreateMapEntryContext>,
        player: Option<CreateMapPlayerContext>,
        map_difficulty: impl FnOnce(u32, Difficulty) -> Option<CreateMapDifficultyContext>,
        active_instance_lock: Option<CreateMapInstanceLockContext>,
        existing_instance_map: impl FnOnce(u32, u32) -> Option<ExistingInstanceMapContext>,
    ) -> u32 {
        let Some(player) = player else {
            return 0;
        };
        let Some(entry) = entry else {
            return 0;
        };

        match entry.kind {
            CreateMapEntryKind::BattlegroundOrArena => {
                if self
                    .instance_ids_pending_retirement_like_cpp
                    .contains_key(&player.battleground_id)
                {
                    0
                } else {
                    player.battleground_id
                }
            }
            CreateMapEntryKind::Dungeon => {
                let group = player.group;
                let difficulty = group
                    .map(|group| group.difficulty_id)
                    .unwrap_or(player.player_difficulty_id);
                let Some(difficulty_context) = map_difficulty(entry.map_id, difficulty) else {
                    return 0;
                };

                let mut instance_id = 0;
                if let Some(lock) = active_instance_lock {
                    instance_id = lock.instance_id;
                } else if !difficulty_context.has_reset_schedule {
                    instance_id = group
                        .map(|group| group.recent_instance_id)
                        .unwrap_or(player.player_recent_instance_id);
                }

                if instance_id == 0 {
                    return 0;
                }
                if self
                    .instance_ids_pending_retirement_like_cpp
                    .contains_key(&instance_id)
                {
                    return 0;
                }

                let existing = self.find_map(entry.map_id, instance_id).map(|map| {
                    ExistingInstanceMapContext {
                        instance_lock_token: map.instance_lock_token(),
                    }
                });
                let existing =
                    existing.or_else(|| existing_instance_map(entry.map_id, instance_id));
                if !difficulty_context.is_instance_id_bound
                    && let (Some(lock), Some(existing)) = (active_instance_lock, existing)
                    && existing.instance_lock_token != Some(lock.token)
                {
                    return 0;
                }

                instance_id
            }
            CreateMapEntryKind::Garrison => player.guid_counter as u32,
            CreateMapEntryKind::World => {
                if entry.split_by_faction {
                    player.team_id
                } else {
                    0
                }
            }
        }
    }

    pub fn find_map(&self, map_id: u32, instance_id: u32) -> Option<&ManagedMap> {
        self.maps.get(&MapKey::new(map_id, instance_id))
    }

    pub fn find_map_mut(&mut self, map_id: u32, instance_id: u32) -> Option<&mut ManagedMap> {
        self.maps.get_mut(&MapKey::new(map_id, instance_id))
    }

    pub fn instance_reset_snapshot_like_cpp(
        &self,
        map_id: u32,
        instance_id: u32,
    ) -> Option<InstanceResetMapSnapshotLikeCpp> {
        let key = MapKey::new(map_id, instance_id);
        let map = self.maps.get(&key)?;
        if !map.kind().is_dungeon() {
            return None;
        }
        Some(InstanceResetMapSnapshotLikeCpp {
            incarnation: self.map_incarnation_like_cpp(key)?,
            difficulty_id: map.difficulty(),
            instance_lock_context: map.instance_lock_context(),
        })
    }

    pub fn reset_instance_at_incarnation_like_cpp(
        &mut self,
        map_id: u32,
        instance_id: u32,
        expected_incarnation: u64,
        lock_is_new: Option<bool>,
    ) -> InstanceResetResultLikeCpp {
        let key = MapKey::new(map_id, instance_id);
        if self.map_incarnation_like_cpp(key) != Some(expected_incarnation) {
            return InstanceResetResultLikeCpp::Other;
        }
        self.reset_instance_like_cpp(map_id, instance_id, lock_is_new)
    }

    /// C++ non-expiry `InstanceMap::Reset` decision (`Maps/Map.cpp:3002-3062`).
    /// Occupant notification and persistent lock/group changes remain with the caller.
    pub fn reset_instance_like_cpp(
        &mut self,
        map_id: u32,
        instance_id: u32,
        lock_is_new: Option<bool>,
    ) -> InstanceResetResultLikeCpp {
        let Some(map) = self.find_map_mut(map_id, instance_id) else {
            return InstanceResetResultLikeCpp::Other;
        };
        if !map.kind().is_dungeon() {
            return InstanceResetResultLikeCpp::Other;
        }
        if lock_is_new == Some(false) {
            return InstanceResetResultLikeCpp::CannotReset;
        }
        if map.have_players() {
            return InstanceResetResultLikeCpp::NotEmpty {
                occupant_guids: map.map().map_reference_order_like_cpp().to_vec(),
            };
        }

        map.set_can_unload(true);
        InstanceResetResultLikeCpp::Success
    }

    /// Execute one synchronous gameplay command inside the single writer for
    /// this exact map instance and return only owned evidence.
    ///
    /// External synchronization remains the caller's responsibility during
    /// the staged migration. No map/entity borrow crosses this boundary, so a
    /// later actor-backed driver can preserve the same command contract.
    pub fn execute_map_command_like_cpp(
        &mut self,
        map_id: u32,
        instance_id: u32,
        command: MapCommandLikeCpp,
    ) -> MapCommandOutcomeLikeCpp {
        let key = MapKey::new(map_id, instance_id);
        let Some(managed) = self.maps.get_mut(&key) else {
            return MapCommandOutcomeLikeCpp::missing_map(key, command);
        };
        managed.runtime.execute(command)
    }

    pub fn do_for_all_maps<F>(&self, mut worker: F)
    where
        F: FnMut(&ManagedMap),
    {
        for map in self.maps.values() {
            worker(map);
        }
    }

    pub fn do_for_all_maps_mut<F>(&mut self, mut worker: F)
    where
        F: FnMut(&mut ManagedMap),
    {
        for map in self.maps.values_mut() {
            worker(map);
        }
    }

    /// Visit only the map incarnations admitted by one split tick.
    ///
    /// A session phase runs after the manager releases its guard.  A map can
    /// therefore be destroyed and recreated under the same [`MapKey`] before
    /// the remaining phases resume.  C++ continues with the object that was
    /// admitted by `MapManager::Update`; a replacement must not receive the
    /// old tick's respawn or object phases.  Keep this filter beside the tick
    /// plan rather than making callers reconstruct the lifetime check.
    pub fn for_admitted_maps_mut_like_cpp<F>(
        &mut self,
        participants: &[MapTickParticipantLikeCpp],
        mut worker: F,
    ) where
        F: FnMut(&mut ManagedMap),
    {
        for participant in participants {
            if self.map_incarnation_like_cpp(participant.key) != Some(participant.incarnation) {
                continue;
            }
            let Some(map) = self.maps.get_mut(&participant.key) else {
                continue;
            };
            worker(map);
        }
    }

    pub fn do_for_all_maps_with_map_id<F>(&self, map_id: u32, mut worker: F)
    where
        F: FnMut(&ManagedMap),
    {
        let start = MapKey::new(map_id, 0);
        let end = MapKey::new(map_id, u32::MAX);
        for (_, map) in self.maps.range(start..=end) {
            worker(map);
        }
    }

    pub fn update(&mut self, diff_ms: u32) -> Option<u32> {
        self.update_with_optional_pool_update_context::<fn(
            &mut Map,
            SpawnObjectType,
            SpawnId,
        ) -> Option<LoadedGridRespawnRecordsLikeCpp>>(diff_ms, None, None)
    }

    pub fn update_with_pool_update_context(
        &mut self,
        diff_ms: u32,
        spawn_store: &SpawnStore,
        pool_mgr: &PoolMgrLikeCpp,
    ) -> Option<u32> {
        self.update_with_optional_pool_update_context(
            diff_ms,
            Some((spawn_store, pool_mgr)),
            None::<
                &mut fn(
                    &mut Map,
                    SpawnObjectType,
                    SpawnId,
                ) -> Option<LoadedGridRespawnRecordsLikeCpp>,
            >,
        )
    }

    pub fn update_with_pool_update_loaded_grid_records_context<L>(
        &mut self,
        diff_ms: u32,
        spawn_store: &SpawnStore,
        pool_mgr: &PoolMgrLikeCpp,
        mut load_record: L,
    ) -> Option<u32>
    where
        L: FnMut(&mut Map, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        self.update_with_optional_pool_update_context(
            diff_ms,
            Some((spawn_store, pool_mgr)),
            Some(&mut load_record),
        )
    }

    pub(super) fn update_with_optional_pool_update_context<L>(
        &mut self,
        diff_ms: u32,
        pool_update: Option<(&SpawnStore, &PoolMgrLikeCpp)>,
        load_record: Option<&mut L>,
    ) -> Option<u32>
    where
        L: FnMut(&mut Map, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let plan = self.begin_tick_like_cpp(diff_ms).into_started()?;
        let effective = plan.effective_diff_ms();
        self.resume_tick_with_creature_update_owner_like_cpp(
            plan,
            pool_update,
            load_record,
            MapCreatureUpdateOwnerLikeCpp::CanonicalMap,
        )
        .expect_resumed_like_cpp();
        Some(effective)
    }

    pub fn num_instances(&self) -> u32 {
        self.maps
            .values()
            .filter(|map| map.kind().is_dungeon())
            .count() as u32
    }

    pub fn num_players_in_instances(&self) -> u32 {
        self.maps
            .values()
            .filter(|map| map.kind().is_dungeon())
            .map(ManagedMap::player_count)
            .sum()
    }

    pub fn init_instance_ids(&mut self, max_existing_instance_id: u64) {
        self.instance_ids
            .init_instance_ids(max_existing_instance_id);
    }

    pub fn register_instance_id(&mut self, instance_id: u32) {
        self.instance_ids.register_instance_id(instance_id);
    }

    pub fn generate_instance_id(&mut self) -> Option<u32> {
        self.instance_ids.generate_instance_id()
    }

    pub fn free_instance_id(&mut self, instance_id: u32) {
        if !self
            .instance_ids_pending_retirement_like_cpp
            .contains_key(&instance_id)
        {
            self.instance_ids.free_instance_id(instance_id);
        }
    }

    pub fn next_instance_id(&self) -> u32 {
        self.instance_ids.next_instance_id()
    }

    pub fn map_updater(&self) -> &MapUpdater {
        &self.updater
    }

    pub fn map_updater_mut(&mut self) -> &mut MapUpdater {
        &mut self.updater
    }

    pub fn increase_scheduled_scripts_count(&mut self) {
        self.scheduled_scripts += 1;
    }

    pub fn decrease_scheduled_script_count(&mut self) {
        self.scheduled_scripts = self.scheduled_scripts.saturating_sub(1);
    }

    pub fn decrease_scheduled_script_count_by(&mut self, count: usize) {
        self.scheduled_scripts = self.scheduled_scripts.saturating_sub(count);
    }

    pub const fn is_script_scheduled(&self) -> bool {
        self.scheduled_scripts > 0
    }
}
