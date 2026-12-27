use super::*;
impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    /// Executes the safe map-local half of actions returned by represented C++
    /// `PoolMgr::UpdatePool` planning.
    ///
    /// C++ anchors:
    /// - `PoolMgr.cpp:183-257` `DespawnObject` / `Despawn1Object` removes
    ///   current map objects and optionally removes respawn timers.
    /// - `PoolMgr.cpp:353-403` `Spawn1Object` / `ReSpawn1Object` create only
    ///   on loaded grids; RustyCore reports that missing runtime instead of
    ///   creating DB-backed entities in `wow-map`.
    pub(in crate::map) fn apply_pool_typed_spawn_plan_safe_map_actions_like_cpp(
        &mut self,
        plan: &PoolTypedSpawnPlanLikeCpp,
        spawn_store: &SpawnStore,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
    ) {
        self.apply_pool_typed_spawn_plan_loaded_grid_records_like_cpp::<
            fn(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
        >(plan, spawn_store, summary, None);
    }

    pub(in crate::map) fn apply_pool_typed_spawn_plan_loaded_grid_records_like_cpp<L>(
        &mut self,
        plan: &PoolTypedSpawnPlanLikeCpp,
        spawn_store: &SpawnStore,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
        mut load_record: Option<&mut L>,
    ) where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        if let Some(object_plan) = plan.object_plan.as_ref() {
            self.apply_pool_spawn_object_plan_loaded_grid_records_like_cpp(
                object_plan,
                spawn_store,
                summary,
                load_record.as_deref_mut(),
            );
        }
    }

    pub(super) fn apply_pool_spawn_pool_plan_loaded_grid_records_like_cpp<L>(
        &mut self,
        plan: &PoolSpawnPoolPlanLikeCpp,
        spawn_store: &SpawnStore,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
        mut load_record: Option<&mut L>,
    ) where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        for subplan in &plan.subplans {
            self.apply_pool_typed_spawn_plan_loaded_grid_records_like_cpp(
                subplan,
                spawn_store,
                summary,
                load_record.as_deref_mut(),
            );
        }
    }

    pub(super) fn apply_pool_despawn_pool_plan_safe_map_actions_like_cpp(
        &mut self,
        plan: &PoolDespawnPoolPlanLikeCpp,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
    ) {
        for subplan in &plan.subplans {
            self.apply_pool_typed_despawn_plan_safe_map_actions_like_cpp(subplan, summary);
        }
    }

    fn apply_pool_typed_despawn_plan_safe_map_actions_like_cpp(
        &mut self,
        plan: &PoolTypedDespawnPlanLikeCpp,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
    ) {
        if let Some(object_plan) = plan.object_plan.as_ref() {
            self.apply_pool_despawn_object_plan_safe_map_actions_like_cpp(object_plan, summary);
        }
    }

    fn apply_pool_despawn_object_plan_safe_map_actions_like_cpp(
        &mut self,
        plan: &PoolDespawnObjectPlanLikeCpp,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
    ) {
        let mut child_pool_plans = plan.child_pool_plans.iter();
        for action in &plan.actions {
            match *action {
                PoolSpawnObjectActionLikeCpp::DespawnOne {
                    kind: PoolMemberKindLikeCpp::Pool,
                    ..
                } => {
                    if let Some(child_plan) = child_pool_plans.next() {
                        self.apply_pool_despawn_pool_plan_safe_map_actions_like_cpp(
                            child_plan, summary,
                        );
                    } else {
                        summary.pool_unsupported_action_kind += 1;
                    }
                }
                other => match other {
                    PoolSpawnObjectActionLikeCpp::DespawnOne { kind, guid } => {
                        self.apply_pool_despawn_one_safe_map_action_like_cpp(
                            kind,
                            guid,
                            !plan.always_delete_respawn_time,
                            summary,
                        );
                    }
                    PoolSpawnObjectActionLikeCpp::RemoveRespawnTime { kind, guid } => {
                        let Some(object_type) =
                            pool_member_kind_to_spawn_object_type_like_cpp(kind)
                        else {
                            return;
                        };
                        if self
                            .remove_respawn_time_like_cpp(object_type, guid as SpawnId)
                            .is_some()
                        {
                            summary.pool_respawn_timers_removed += 1;
                        } else {
                            summary.pool_respawn_timers_missing += 1;
                        }
                    }
                    PoolSpawnObjectActionLikeCpp::SpawnOne { .. }
                    | PoolSpawnObjectActionLikeCpp::RespawnOne { .. } => {}
                },
            }
        }
    }

    fn apply_pool_spawn_object_plan_loaded_grid_records_like_cpp<L>(
        &mut self,
        plan: &PoolSpawnObjectPlanLikeCpp,
        spawn_store: &SpawnStore,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
        mut load_record: Option<&mut L>,
    ) where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let mut child_spawn_plans = plan.child_pool_spawn_plans.iter();
        let mut child_despawn_plans = plan.child_pool_despawn_plans.iter();
        for action in &plan.actions {
            match *action {
                PoolSpawnObjectActionLikeCpp::SpawnOne {
                    kind: PoolMemberKindLikeCpp::Pool,
                    ..
                } => {
                    if let Some(child_plan) = child_spawn_plans.next() {
                        self.apply_pool_spawn_pool_plan_loaded_grid_records_like_cpp(
                            child_plan,
                            spawn_store,
                            summary,
                            load_record.as_deref_mut(),
                        );
                    } else {
                        summary.pool_unsupported_action_kind += 1;
                    }
                }
                PoolSpawnObjectActionLikeCpp::DespawnOne {
                    kind: PoolMemberKindLikeCpp::Pool,
                    ..
                } => {
                    if let Some(child_plan) = child_despawn_plans.next() {
                        self.apply_pool_despawn_pool_plan_safe_map_actions_like_cpp(
                            child_plan, summary,
                        );
                    } else {
                        summary.pool_unsupported_action_kind += 1;
                    }
                }
                PoolSpawnObjectActionLikeCpp::RespawnOne {
                    kind: PoolMemberKindLikeCpp::Pool,
                    ..
                }
                | PoolSpawnObjectActionLikeCpp::RemoveRespawnTime {
                    kind: PoolMemberKindLikeCpp::Pool,
                    ..
                } => {}
                other => self.apply_pool_spawn_object_action_loaded_grid_records_like_cpp(
                    other,
                    spawn_store,
                    summary,
                    load_record.as_deref_mut(),
                ),
            }
        }
    }

    fn apply_pool_spawn_object_action_loaded_grid_records_like_cpp<L>(
        &mut self,
        action: PoolSpawnObjectActionLikeCpp,
        spawn_store: &SpawnStore,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
        load_record: Option<&mut L>,
    ) where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        match action {
            PoolSpawnObjectActionLikeCpp::DespawnOne { kind, guid } => {
                self.apply_pool_despawn_one_safe_map_action_like_cpp(kind, guid, true, summary);
            }
            PoolSpawnObjectActionLikeCpp::RespawnOne { kind, guid } => {
                self.apply_pool_despawn_one_safe_map_action_like_cpp(kind, guid, false, summary);
                self.report_pool_spawn_one_action_like_cpp(
                    kind,
                    guid,
                    true,
                    spawn_store,
                    summary,
                    load_record,
                );
            }
            PoolSpawnObjectActionLikeCpp::RemoveRespawnTime { kind, guid } => {
                let Some(object_type) = pool_member_kind_to_spawn_object_type_like_cpp(kind) else {
                    return;
                };
                if self
                    .remove_respawn_time_like_cpp(object_type, guid as SpawnId)
                    .is_some()
                {
                    summary.pool_respawn_timers_removed += 1;
                } else {
                    summary.pool_respawn_timers_missing += 1;
                }
            }
            PoolSpawnObjectActionLikeCpp::SpawnOne { kind, guid } => {
                self.report_pool_spawn_one_action_like_cpp(
                    kind,
                    guid,
                    false,
                    spawn_store,
                    summary,
                    load_record,
                );
            }
        }
    }

    fn apply_pool_despawn_one_safe_map_action_like_cpp(
        &mut self,
        kind: PoolMemberKindLikeCpp,
        spawn_id: u64,
        save_respawn_time: bool,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
    ) {
        let spawn_id = spawn_id as SpawnId;
        let guids = match kind {
            PoolMemberKindLikeCpp::Creature => {
                self.creature_spawn_id_store_guids_like_cpp(spawn_id)
            }
            PoolMemberKindLikeCpp::GameObject => {
                self.gameobject_spawn_id_store_guids_like_cpp(spawn_id)
            }
            PoolMemberKindLikeCpp::Pool => {
                summary.pool_unsupported_action_kind += 1;
                return;
            }
        };

        for guid in guids {
            if self.map_object_record(guid).is_none() {
                summary.pool_stale_index_entries += 1;
                continue;
            }
            if save_respawn_time {
                let info = match kind {
                    PoolMemberKindLikeCpp::Creature => {
                        crate::pool::dynamic_despawn_respawn_info_like_cpp(
                            self.get_typed_creature(guid),
                            None,
                        )
                    }
                    PoolMemberKindLikeCpp::GameObject => {
                        crate::pool::dynamic_despawn_respawn_info_like_cpp(
                            None,
                            self.get_typed_game_object(guid),
                        )
                    }
                    PoolMemberKindLikeCpp::Pool => None,
                };
                if let Some(info) = info {
                    let _ = self.add_respawn_info_like_cpp(info);
                }
            }
            match self.remove_from_map_like_cpp(guid, true) {
                Ok(_removed) => {
                    summary.pool_objects_removed += 1;
                }
                Err(RemoveFromMapError::ObjectNotFound { .. }) => {
                    summary.pool_stale_index_entries += 1;
                }
                Err(_error) => {
                    summary.pool_remove_errors += 1;
                }
            }
        }
    }

    fn report_pool_spawn_one_action_like_cpp<L>(
        &mut self,
        kind: PoolMemberKindLikeCpp,
        spawn_id: u64,
        respawn: bool,
        spawn_store: &SpawnStore,
        summary: &mut ProcessRespawnsSafeSideEffectsSummaryLikeCpp,
        load_record: Option<&mut L>,
    ) where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let Some(object_type) = pool_member_kind_to_spawn_object_type_like_cpp(kind) else {
            summary.pool_unsupported_action_kind += 1;
            return;
        };
        let spawn_id = spawn_id as SpawnId;
        let Some(spawn_data) = spawn_store.spawn_data(object_type, spawn_id) else {
            summary.pool_spawn_actions_missing_spawn_data += 1;
            return;
        };
        let cell = cell_from_world(spawn_data.spawn_point.x, spawn_data.spawn_point.y);
        let grid = GridCoord::new(cell.grid_x(), cell.grid_y());
        if !self.is_grid_loaded(grid) {
            summary.pool_spawn_actions_skipped_unloaded_grid += 1;
            return;
        }

        let Some(load_record) = load_record else {
            summary.pool_spawn_actions_blocked_loaded_grid += 1;
            summary
                .pool_spawn_action_load_plans
                .push(PoolSpawnActionLoadPlanLikeCpp {
                    object_type,
                    spawn_id,
                    respawn,
                });
            return;
        };

        let Some(records) = load_record(self, object_type, spawn_id) else {
            summary.pool_spawn_actions_blocked_loaded_grid += 1;
            summary
                .pool_spawn_action_load_plans
                .push(PoolSpawnActionLoadPlanLikeCpp {
                    object_type,
                    spawn_id,
                    respawn,
                });
            return;
        };

        for pre_add_record in records.pre_add_records {
            let _ = self.add_map_object_record_to_map_like_cpp(pre_add_record);
        }
        let primary_record = records.primary_record;
        let loaded_grid_primary_record = primary_record.clone();
        match self.add_map_object_record_to_map_like_cpp(primary_record) {
            Ok(_outcome) => {
                summary.executed_loaded_grid_respawns += 1;
                summary
                    .loaded_grid_primary_records
                    .push(loaded_grid_primary_record);
            }
            Err(_error) => {
                summary.blocked_loaded_grid_respawn_add_to_map += 1;
            }
        }
    }

    /// Map-owned facade for a direct C++ `PoolMgr::DespawnPool(spawns, pool_id,
    /// alwaysDeleteRespawnTime)` call.
    ///
    /// Ownership stays one-way: `PoolMgrLikeCpp` plans and mutates only this
    /// map's canonical `SpawnedPoolDataLikeCpp`; `Map` then applies only safe
    /// map-local Creature/GameObject removal and respawn-timer deletion actions
    /// already represented by the plan. It does not fabricate live records,
    /// persist DB state, or fan out packets/scripts/AI.
    pub fn despawn_pool_safe_map_actions_like_cpp(
        &mut self,
        pool_mgr: &PoolMgrLikeCpp,
        pool_id: u32,
        always_delete_respawn_time: bool,
    ) -> Result<ProcessRespawnsSafeSideEffectsSummaryLikeCpp, PoolMgrPlanErrorLikeCpp> {
        let plan = pool_mgr.despawn_pool_plan_like_cpp(
            &mut self.pool_data,
            pool_id,
            always_delete_respawn_time,
        )?;
        let mut summary = ProcessRespawnsSafeSideEffectsSummaryLikeCpp::default();
        self.apply_pool_despawn_pool_plan_safe_map_actions_like_cpp(&plan, &mut summary);
        Ok(summary)
    }

    /// Map-owned facade for a direct C++ `PoolMgr::SpawnPool(spawns, pool_id)`
    /// call over an already loaded canonical map.
    ///
    /// Ownership stays one-way: caller-owned canonical metadata and
    /// `PoolMgrLikeCpp` feed a deterministic `SpawnPool` plan that mutates this
    /// map's canonical `SpawnedPoolDataLikeCpp`; `Map` then consumes only
    /// loaded-grid `Spawn1Object`/recursive child-pool actions through the
    /// caller-supplied typed record loader. `wow-map` does not read DB, create
    /// dummy records, persist state, touch sessions/ObjectAccessor, or fan out.
    pub fn spawn_pool_loaded_grid_records_like_cpp<L>(
        &mut self,
        pool_mgr: &PoolMgrLikeCpp,
        pool_id: u32,
        spawn_store: &SpawnStore,
        explicit_roll_for: impl FnMut(PoolMemberKindLikeCpp, u32) -> f32,
        choose_equal: impl FnMut(&[PoolObjectLikeCpp], usize) -> Vec<usize>,
        mut load_record: L,
    ) -> Result<ProcessRespawnsSafeSideEffectsSummaryLikeCpp, PoolMgrPlanErrorLikeCpp>
    where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let plan = pool_mgr.spawn_pool_plan_like_cpp(
            &mut self.pool_data,
            pool_id,
            explicit_roll_for,
            choose_equal,
        )?;
        let mut summary = ProcessRespawnsSafeSideEffectsSummaryLikeCpp::default();
        self.apply_pool_spawn_pool_plan_loaded_grid_records_like_cpp(
            &plan,
            spawn_store,
            &mut summary,
            Some(&mut load_record),
        );
        Ok(summary)
    }

    /// Map-owned facade for C++ `PoolMgr::UpdatePool<T>` (`GameObject.cpp:1396`, Wave P2.226).
    #[allow(clippy::too_many_arguments)]
    pub fn update_pool_loaded_grid_records_like_cpp<R, C, L>(
        &mut self,
        pool_id: u32,
        object_type: SpawnObjectType,
        trigger_spawn_id: SpawnId,
        spawn_store: &SpawnStore,
        pool_mgr: &PoolMgrLikeCpp,
        mut explicit_roll_for: R,
        mut choose_equal: C,
        mut load_record: L,
    ) -> Result<ProcessRespawnsSafeSideEffectsSummaryLikeCpp, PoolMgrPlanErrorLikeCpp>
    where
        R: FnMut(PoolMemberKindLikeCpp, u32) -> f32,
        C: FnMut(&[PoolObjectLikeCpp], usize) -> Vec<usize>,
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let plan = pool_mgr.update_pool_plan_like_cpp(
            &mut self.pool_data,
            pool_id,
            object_type,
            trigger_spawn_id,
            &mut explicit_roll_for,
            &mut choose_equal,
        )?;
        let mut summary = ProcessRespawnsSafeSideEffectsSummaryLikeCpp::default();
        self.apply_pool_typed_spawn_plan_loaded_grid_records_like_cpp(
            &plan,
            spawn_store,
            &mut summary,
            Some(&mut load_record),
        );
        Ok(summary)
    }

    /// C++ `Map` constructor calls `sPoolMgr->InitPoolsForMap(this)` before
    /// startup respawn and spawn-group initialization. This represented seam
    /// applies deterministic autospawn `SpawnPool` plans into the map-owned
    /// `SpawnedPoolDataLikeCpp` and returns action records for future live
    /// `Spawn1Object`/`ReSpawn1Object`/`DespawnObject` owners; it does not create
    /// entities or fan out packets.
    pub fn init_pools_for_map_like_cpp(
        &mut self,
        pool_mgr: &PoolMgrLikeCpp,
        explicit_roll_for: impl FnMut(PoolMemberKindLikeCpp, u32) -> f32,
        choose_equal: impl FnMut(&[PoolObjectLikeCpp], usize) -> Vec<usize>,
    ) -> PoolInitForMapPlanLikeCpp {
        pool_mgr.init_pools_for_map_plan_like_cpp(
            self.map_id,
            &mut self.pool_data,
            explicit_roll_for,
            choose_equal,
        )
    }
}
