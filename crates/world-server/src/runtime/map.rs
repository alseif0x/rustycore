//! Canonical map respawn persistence, periodic work, and update loops.

use wow_persistence::{
    GameEventPersistenceMutationLikeCpp, GameEventPersistenceMutationOutcomeLikeCpp,
    GameEventPersistencePortLikeCpp,
};

use super::map_tick::canonical_map_tick_begin_like_cpp;
use super::*;
#[cfg(test)]
pub(crate) use wow_world_spawn::creature_addon_provenance::creature_addon_spell_x_spell_visual_id_like_cpp;

/// Supply the Group owner's loaded-difficulty port from the DB2 store.
///
/// `wow-social` owns the Group rules but must not depend on a data adapter, so
/// the composition root binds the port to the concrete `wow_data` store. Both
/// the trait and the store are foreign to this crate, so the binding is an
/// explicit borrowing adapter rather than a blanket impl. Every method forwards
/// to the existing C++-anchored validation unchanged.
pub(crate) struct GroupDifficultyStorePortLikeCpp<'a>(pub(crate) &'a wow_data::DifficultyStore);

impl wow_social::group::GroupDifficultyValidatorLikeCpp for GroupDifficultyStorePortLikeCpp<'_> {
    fn check_loaded_dungeon_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        self.0
            .check_loaded_dungeon_difficulty_id_like_cpp(difficulty)
    }

    fn check_loaded_raid_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        self.0.check_loaded_raid_difficulty_id_like_cpp(difficulty)
    }

    fn check_loaded_legacy_raid_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        self.0
            .check_loaded_legacy_raid_difficulty_id_like_cpp(difficulty)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalRespawnConditionSchedulerLikeCpp {
    pub(crate) timer_ms: u32,
    pub(crate) interval_ms: u32,
}

impl CanonicalRespawnConditionSchedulerLikeCpp {
    pub(crate) fn new(interval_ms: u32) -> Self {
        let interval_ms = interval_ms.max(1);
        Self {
            timer_ms: interval_ms,
            interval_ms,
        }
    }

    pub(crate) fn update(&mut self, diff_ms: u32) -> bool {
        if self.timer_ms <= diff_ms {
            self.timer_ms = self.interval_ms;
            true
        } else {
            self.timer_ms -= diff_ms;
            false
        }
    }

    #[cfg(test)]
    pub(crate) const fn timer_ms(&self) -> u32 {
        self.timer_ms
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(crate) struct RespawnDbDeleteLikeCpp {
    pub(crate) object_type: wow_map::SpawnObjectType,
    pub(crate) spawn_id: wow_map::SpawnId,
    pub(crate) map_id: u16,
    pub(crate) instance_id: u32,
    pub(crate) mutation: RespawnPersistenceMutationLikeCpp,
}

#[derive(Debug, Clone)]
pub(crate) enum RespawnDbDeleteQueueOutcomeLikeCpp {
    Queued(RespawnDbDeleteLikeCpp),
    SkippedNonWorldMap,
    SkippedInstanceableMap,
    SkippedInvalidMapId,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(crate) struct RespawnDbSaveLikeCpp {
    pub(crate) object_type: wow_map::SpawnObjectType,
    pub(crate) spawn_id: wow_map::SpawnId,
    pub(crate) respawn_time: i64,
    pub(crate) map_id: u16,
    pub(crate) instance_id: u32,
    pub(crate) mutation: RespawnPersistenceMutationLikeCpp,
}

#[derive(Debug, Clone)]
pub(crate) enum RespawnDbSaveQueueOutcomeLikeCpp {
    Queued(RespawnDbSaveLikeCpp),
    SkippedNonWorldMap,
    SkippedInstanceableMap,
    SkippedInvalidMapId,
}

pub(crate) fn queue_respawn_db_delete_like_cpp(
    map_kind: wow_map::ManagedMapKind,
    map_is_instanceable: bool,
    map_id: u32,
    instance_id: u32,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
) -> RespawnDbDeleteQueueOutcomeLikeCpp {
    if !matches!(map_kind, wow_map::ManagedMapKind::World) {
        return RespawnDbDeleteQueueOutcomeLikeCpp::SkippedNonWorldMap;
    }
    if map_is_instanceable {
        return RespawnDbDeleteQueueOutcomeLikeCpp::SkippedInstanceableMap;
    }

    let Ok(map_id) = u16::try_from(map_id) else {
        return RespawnDbDeleteQueueOutcomeLikeCpp::SkippedInvalidMapId;
    };

    let mutation = RespawnPersistenceMutationLikeCpp::Delete {
        key: RespawnPersistenceKeyLikeCpp {
            object_type_raw: u16::from(object_type as u8),
            spawn_id,
            map_id,
            instance_id,
        },
    };
    RespawnDbDeleteQueueOutcomeLikeCpp::Queued(RespawnDbDeleteLikeCpp {
        object_type,
        spawn_id,
        map_id,
        instance_id,
        mutation,
    })
}

pub(crate) fn queue_respawn_db_save_like_cpp(
    map_kind: wow_map::ManagedMapKind,
    map_is_instanceable: bool,
    map_id: u32,
    instance_id: u32,
    info: wow_map::RespawnInfoLikeCpp,
) -> RespawnDbSaveQueueOutcomeLikeCpp {
    if !matches!(map_kind, wow_map::ManagedMapKind::World) {
        return RespawnDbSaveQueueOutcomeLikeCpp::SkippedNonWorldMap;
    }
    if map_is_instanceable {
        return RespawnDbSaveQueueOutcomeLikeCpp::SkippedInstanceableMap;
    }

    let Ok(map_id) = u16::try_from(map_id) else {
        return RespawnDbSaveQueueOutcomeLikeCpp::SkippedInvalidMapId;
    };

    let mutation = RespawnPersistenceMutationLikeCpp::Save {
        key: RespawnPersistenceKeyLikeCpp {
            object_type_raw: u16::from(info.object_type as u8),
            spawn_id: info.spawn_id,
            map_id,
            instance_id,
        },
        respawn_time: info.respawn_time,
    };
    RespawnDbSaveQueueOutcomeLikeCpp::Queued(RespawnDbSaveLikeCpp {
        object_type: info.object_type,
        spawn_id: info.spawn_id,
        respawn_time: info.respawn_time,
        map_id,
        instance_id,
        mutation,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GameEventWorldEventStateDbOperationKindLikeCpp {
    Save,
    Delete,
}

#[derive(Debug, Clone)]
pub(crate) struct GameEventWorldEventStateDbOperationLikeCpp {
    pub(crate) event_id: u8,
    pub(crate) kind: GameEventWorldEventStateDbOperationKindLikeCpp,
    pub(crate) delete_condition_saves: bool,
    pub(crate) delete_world_event_state: bool,
    pub(crate) mutation: GameEventPersistenceMutationLikeCpp,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct GameEventWorldEventStateDbBridgeSummaryLikeCpp {
    pub(crate) saves_queued: usize,
    pub(crate) saves_executed: usize,
    pub(crate) saves_failed: usize,
    pub(crate) saves_skipped_event_id_out_of_range: usize,
    pub(crate) saves_skipped_missing_event: usize,
    pub(crate) deletes_queued: usize,
    pub(crate) deletes_executed: usize,
    pub(crate) deletes_failed: usize,
    pub(crate) deletes_skipped_event_id_out_of_range: usize,
    pub(crate) condition_delete_rows_queued: usize,
    pub(crate) condition_delete_rows_executed: usize,
    pub(crate) condition_delete_rows_failed: usize,
    pub(crate) operations: Vec<GameEventWorldEventStateDbOperationLikeCpp>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(crate) struct GameEventQuestCompleteConditionSaveDbOperationLikeCpp {
    pub(crate) event_id: u8,
    pub(crate) condition_id: u32,
    pub(crate) mutation: GameEventPersistenceMutationLikeCpp,
}

#[allow(dead_code)]
#[derive(Debug, Default, Clone)]
pub(crate) struct GameEventQuestCompleteDbBridgeSummaryLikeCpp {
    pub(crate) condition_save_updates_queued: usize,
    pub(crate) condition_save_updates_executed: usize,
    pub(crate) condition_save_updates_failed: usize,
    pub(crate) condition_save_updates_skipped_non_progress: usize,
    pub(crate) world_event_state_save_requested: usize,
    pub(crate) force_game_event_update_requested: usize,
    pub(crate) save_world_event_state_requested: bool,
    pub(crate) force_game_event_update_requested_flag: bool,
    pub(crate) world_event_state_summary: GameEventWorldEventStateDbBridgeSummaryLikeCpp,
    pub(crate) operations: Vec<GameEventQuestCompleteConditionSaveDbOperationLikeCpp>,
}

pub(crate) async fn load_groups_from_character_database_like_cpp(
    persistence: &dyn wow_persistence::RepresentedGroupStartupLoadPortLikeCpp,
    group_registry: &GroupRegistry,
    difficulty_store: &wow_data::DifficultyStore,
) -> Result<GroupLoadSummaryLikeCpp> {
    let (characters, groups, members) = match persistence.load_represented_groups_like_cpp().await {
        wow_persistence::RepresentedGroupStartupLoadOutcomeLikeCpp::Loaded {
            characters,
            groups,
            members,
        } => (characters, groups, members),
        wow_persistence::RepresentedGroupStartupLoadOutcomeLikeCpp::Failed { stage, reason } => {
            anyhow::bail!("represented Group startup persistence failed at {stage:?}: {reason}")
        }
    };
    let character_cache = characters
        .into_iter()
        .filter(|character| character.guid != 0)
        .map(|character| {
            (
                character.guid,
                GroupMemberCharacterLikeCpp {
                    name: character.name,
                    race: character.race,
                    class: character.class,
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let group_rows = groups.into_iter().map(|row| GroupDbRowLikeCpp {
        leader_guid_low: row.leader_guid_low,
        loot_method: row.loot_method,
        looter_guid_low: row.looter_guid_low,
        loot_threshold: row.loot_threshold,
        target_icons: row.target_icons,
        group_flags: row.group_flags,
        dungeon_difficulty_id: row.dungeon_difficulty_id,
        raid_difficulty_id: row.raid_difficulty_id,
        legacy_raid_difficulty_id: row.legacy_raid_difficulty_id,
        master_looter_guid_low: row.master_looter_guid_low,
        db_store_id: row.db_store_id,
        lfg_dungeon_id: row.lfg_dungeon_id,
        lfg_state: row.lfg_state,
    });
    let member_rows = members.into_iter().map(|row| GroupMemberDbRowLikeCpp {
        db_store_id: row.db_store_id,
        member_guid_low: row.member_guid_low,
        member_flags: row.member_flags,
        subgroup: row.subgroup,
        roles: row.roles,
    });

    Ok(load_groups_from_db_rows_like_cpp(
        group_registry,
        group_rows,
        member_rows,
        &character_cache,
        &GroupDifficultyStorePortLikeCpp(difficulty_store),
    ))
}

#[allow(dead_code)]
pub(crate) fn materialize_game_event_quest_complete_db_bridge_like_cpp(
    outcome: &spawn_store_loader::GameEventQuestCompleteOutcomeLikeCpp,
    metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
) -> GameEventQuestCompleteDbBridgeSummaryLikeCpp {
    let mut summary = GameEventQuestCompleteDbBridgeSummaryLikeCpp::default();
    let spawn_store_loader::GameEventQuestCompleteOutcomeLikeCpp::Progress(
        spawn_store_loader::GameEventConditionProgressOutcomeLikeCpp::Progressed(progress),
    ) = outcome
    else {
        summary.condition_save_updates_skipped_non_progress += 1;
        return summary;
    };

    if progress.save_world_event_state_requested {
        summary.world_event_state_save_requested += 1;
        summary.save_world_event_state_requested = true;
    }
    if progress.force_game_event_update_requested {
        summary.force_game_event_update_requested += 1;
        summary.force_game_event_update_requested_flag = true;
    }

    summary.condition_save_updates_queued += 1;
    summary
        .operations
        .push(GameEventQuestCompleteConditionSaveDbOperationLikeCpp {
            event_id: progress.persistence_event_id,
            condition_id: progress.condition_id,
            mutation: GameEventPersistenceMutationLikeCpp::ReplaceConditionSave {
                event_id: progress.persistence_event_id,
                condition_id: progress.condition_id,
                done: progress.done_after,
            },
        });

    if progress.save_world_event_state_requested {
        game_event_world_event_state_db_save_operation_like_cpp(
            progress.event_id,
            metadata,
            &mut summary.world_event_state_summary,
        );
    }

    summary
}

#[allow(dead_code)]
pub(crate) async fn execute_game_event_quest_complete_condition_save_db_bridge_like_cpp(
    persistence: &dyn GameEventPersistencePortLikeCpp,
    summary: &mut GameEventQuestCompleteDbBridgeSummaryLikeCpp,
) {
    let operation_total = summary.operations.len();
    for (operation_index, operation) in summary.operations.drain(..).enumerate() {
        match persistence
            .execute_mutation_like_cpp(operation.mutation)
            .await
        {
            GameEventPersistenceMutationOutcomeLikeCpp::Applied => {
                summary.condition_save_updates_executed += 1
            }
            GameEventPersistenceMutationOutcomeLikeCpp::Failed { reason } => {
                summary.condition_save_updates_failed += 1;
                tracing::error!(
                    error = %reason,
                    operation_index = operation_index + 1,
                    operation_total,
                    event_id = operation.event_id,
                    condition_id = operation.condition_id,
                    "Failed to execute C++ GameEventMgr quest-complete condition-save DB transaction; continuing live update loop"
                );
            }
        }
    }
}

pub(crate) fn game_event_world_event_state_db_save_operation_like_cpp(
    event_id: u16,
    metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    summary: &mut GameEventWorldEventStateDbBridgeSummaryLikeCpp,
) {
    let Ok(event_id_u8) = u8::try_from(event_id) else {
        summary.saves_skipped_event_id_out_of_range += 1;
        return;
    };
    let Some(event) = metadata.game_event_like_cpp(event_id) else {
        summary.saves_skipped_missing_event += 1;
        return;
    };
    let Ok(next_start) = i64::try_from(event.next_start) else {
        summary.saves_skipped_missing_event += 1;
        return;
    };

    summary.saves_queued += 1;
    summary
        .operations
        .push(GameEventWorldEventStateDbOperationLikeCpp {
            event_id: event_id_u8,
            kind: GameEventWorldEventStateDbOperationKindLikeCpp::Save,
            delete_condition_saves: false,
            delete_world_event_state: false,
            mutation: GameEventPersistenceMutationLikeCpp::SaveWorldEventState {
                event_id: event_id_u8,
                state: event.state_raw,
                next_start,
            },
        });
}

pub(crate) fn game_event_world_event_state_db_delete_operation_like_cpp(
    event_id: u16,
    delete_condition_saves_requested: bool,
    delete_world_event_state_requested: bool,
    summary: &mut GameEventWorldEventStateDbBridgeSummaryLikeCpp,
) {
    if !delete_condition_saves_requested && !delete_world_event_state_requested {
        return;
    }
    let Ok(event_id_u8) = u8::try_from(event_id) else {
        summary.deletes_skipped_event_id_out_of_range += 1;
        return;
    };

    if delete_condition_saves_requested {
        summary.condition_delete_rows_queued += 1;
    }
    if delete_world_event_state_requested {
        summary.deletes_queued += 1;
    }

    summary
        .operations
        .push(GameEventWorldEventStateDbOperationLikeCpp {
            event_id: event_id_u8,
            kind: GameEventWorldEventStateDbOperationKindLikeCpp::Delete,
            delete_condition_saves: delete_condition_saves_requested,
            delete_world_event_state: delete_world_event_state_requested,
            mutation: GameEventPersistenceMutationLikeCpp::DeleteWorldEventState {
                event_id: event_id_u8,
                delete_condition_saves: delete_condition_saves_requested,
                delete_world_event_state: delete_world_event_state_requested,
            },
        });
}

pub(crate) fn materialize_game_event_world_event_state_db_bridge_like_cpp(
    outcome: &spawn_store_loader::GameEventUpdateOutcomeLikeCpp,
    metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
) -> GameEventWorldEventStateDbBridgeSummaryLikeCpp {
    let mut summary = GameEventWorldEventStateDbBridgeSummaryLikeCpp::default();

    for save in &outcome.world_nextphase_finished {
        if save.save_state_requested {
            game_event_world_event_state_db_save_operation_like_cpp(
                save.event_id,
                metadata,
                &mut summary,
            );
        }
    }
    for save in &outcome.world_conditions_save_requested {
        game_event_world_event_state_db_save_operation_like_cpp(
            save.event_id,
            metadata,
            &mut summary,
        );
    }
    for start_outcome in &outcome.start_outcomes {
        if let spawn_store_loader::GameEventStartOutcomeLikeCpp::Started(start) = start_outcome {
            if start.save_world_event_state_requested {
                game_event_world_event_state_db_save_operation_like_cpp(
                    start.event_id,
                    metadata,
                    &mut summary,
                );
            }
        }
    }
    for stop_outcome in &outcome.stop_outcomes {
        if let spawn_store_loader::GameEventStopOutcomeLikeCpp::Stopped(stop) = stop_outcome {
            game_event_world_event_state_db_delete_operation_like_cpp(
                stop.event_id,
                stop.delete_condition_saves_requested,
                stop.delete_world_event_state_requested,
                &mut summary,
            );
        }
    }

    summary
}

pub(crate) async fn execute_game_event_world_event_state_db_bridge_like_cpp(
    persistence: &dyn GameEventPersistencePortLikeCpp,
    summary: &mut GameEventWorldEventStateDbBridgeSummaryLikeCpp,
) {
    let operation_total = summary.operations.len();
    for (operation_index, operation) in summary.operations.drain(..).enumerate() {
        match persistence
            .execute_mutation_like_cpp(operation.mutation)
            .await
        {
            GameEventPersistenceMutationOutcomeLikeCpp::Applied => match operation.kind {
                GameEventWorldEventStateDbOperationKindLikeCpp::Save => summary.saves_executed += 1,
                GameEventWorldEventStateDbOperationKindLikeCpp::Delete => {
                    if operation.delete_world_event_state {
                        summary.deletes_executed += 1;
                    }
                    if operation.delete_condition_saves {
                        summary.condition_delete_rows_executed += 1;
                    }
                }
            },
            GameEventPersistenceMutationOutcomeLikeCpp::Failed { reason } => {
                match operation.kind {
                    GameEventWorldEventStateDbOperationKindLikeCpp::Save => {
                        summary.saves_failed += 1;
                    }
                    GameEventWorldEventStateDbOperationKindLikeCpp::Delete => {
                        if operation.delete_world_event_state {
                            summary.deletes_failed += 1;
                        }
                        if operation.delete_condition_saves {
                            summary.condition_delete_rows_failed += 1;
                        }
                    }
                }
                tracing::error!(
                    error = %reason,
                    operation_index = operation_index + 1,
                    operation_total,
                    event_id = operation.event_id,
                    operation_kind = ?operation.kind,
                    "Failed to execute C++ GameEventMgr world-event state DB transaction; continuing live update loop"
                );
            }
        }
    }
}

#[allow(unused_imports)]
pub(crate) use wow_world_spawn::loaded_grid_records::{
    LoadedGridAreaTriggerLoadSummaryLikeCpp, LoadedGridCreatureRespawnCachesLikeCpp,
    LoadedGridPhaseStores, MapCreatureModelSelectionRandomLikeCpp,
};

pub(crate) fn build_loaded_grid_creature_respawn_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    wow_world_spawn::loaded_grid_records::build_loaded_grid_creature_respawn_record_like_cpp(
        map,
        object_type,
        spawn_id,
        canonical_spawn_metadata,
        caches,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
    )
}

pub(crate) fn build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    wow_world_spawn::loaded_grid_records::build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(
        map,
        object_type,
        spawn_id,
        canonical_spawn_metadata,
        caches,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
    )
}

pub(crate) fn build_loaded_grid_gameobject_respawn_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    wow_world_spawn::loaded_grid_records::build_loaded_grid_gameobject_respawn_record_like_cpp(
        map,
        object_type,
        spawn_id,
        canonical_spawn_metadata,
        caches,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
    )
}

#[allow(dead_code)]
pub(crate) fn build_loaded_grid_area_trigger_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    area_trigger_template_store: &wow_data::AreaTriggerTemplateStore,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    wow_world_spawn::loaded_grid_records::build_loaded_grid_area_trigger_record_like_cpp(
        map,
        object_type,
        spawn_id,
        canonical_spawn_metadata,
        area_trigger_template_store,
        caches,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
    )
}

#[allow(dead_code)]
pub(crate) fn load_loaded_grid_area_triggers_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    area_trigger_template_store: &wow_data::AreaTriggerTemplateStore,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
) -> LoadedGridAreaTriggerLoadSummaryLikeCpp {
    wow_world_spawn::loaded_grid_records::load_loaded_grid_area_triggers_like_cpp(
        manager,
        canonical_spawn_metadata,
        area_trigger_template_store,
        caches,
        wow_world_core::phasing::init_db_phase_shift_like_cpp,
    )
}

/// C++ `Group::Update` periodic tick (`Group.cpp:70-83`): advances every active
/// group's ready-check timer and 2-minute offline-leader handover timer each
/// `tick_interval_ms` and fans out ready-check / leader-handover packets outside locks.
pub(crate) fn spawn_group_ready_check_tick_loop(
    group_registry: Arc<GroupRegistry>,
    player_registry: Arc<PlayerRegistry>,
    tick_interval_ms: u32,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(Duration::from_millis(u64::from(tick_interval_ms)));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            interval.tick().await;

            for (group_guid, events) in
                tick_all_group_ready_checks_like_cpp(&group_registry, tick_interval_ms)
            {
                let Some(group) = group_registry.get(&group_guid) else {
                    continue;
                };
                let recipients = player_registry.group_presences_in_order(&group.members);
                for event in &events {
                    let event: &ReadyCheckEventLikeCpp = event;
                    let bytes = wow_world_social::encode_ready_check_event_bytes_like_cpp(event);
                    for r in &recipients {
                        let _ =
                            player_registry.try_send_current_packet(r.registration, bytes.clone());
                    }
                }
            }
            let snaps = group_registry.snapshots();
            let tr =
                wow_social::group_offline_leader::global_group_leader_offline_tracker_like_cpp();
            let plans =
                tr.tick_offline_group_leader_plans_like_cpp(&snaps, tick_interval_ms, |g| {
                    player_registry.current_registration_like_cpp(g).is_some()
                });
            for p in plans {
                let Ok(out) = group_registry.change_leader_transition_like_cpp(
                    p.group_guid,
                    p.previous_leader,
                    p.new_leader,
                ) else {
                    continue;
                };
                let ms: Vec<_> = out
                    .group
                    .members
                    .iter()
                    .map(|&m| {
                        let s = player_registry.player_name_query_snapshot_like_cpp(m);
                        wow_world_social::OfflineLeaderMemberSnapshotLikeCpp {
                            guid: m,
                            name: s.as_ref().map_or_else(String::new, |n| n.name.clone()),
                            class: s.as_ref().map_or(0, |n| n.class),
                            faction_group: 1,
                            online: player_registry.current_registration_like_cpp(m).is_some(),
                        }
                    })
                    .collect();
                let nm = ms
                    .iter()
                    .find(|m| m.guid == p.new_leader)
                    .map_or("", |m| m.name.as_str());
                let (nl, ups) =
                    wow_world_social::build_offline_leader_handover_realm_packets_like_cpp(
                        &out.group, nm, &ms,
                    );
                for (g, pu) in ups {
                    if let Some(reg) = player_registry.current_registration_like_cpp(g) {
                        let _ = player_registry.try_send_current_realm_packet(reg, nl.clone());
                        let _ = player_registry.try_send_current_realm_packet(reg, pu);
                    }
                }
            }
        }
    })
}

mod update_loop;
pub(crate) use update_loop::{CanonicalMapLifecycleOwnersLikeCpp, spawn_canonical_map_update_loop};

#[cfg(test)]
mod represented_group_startup_tests {
    use super::*;
    use wow_persistence::{
        PersistenceFutureLikeCpp, RepresentedGroupStartupLoadOutcomeLikeCpp,
        RepresentedGroupStartupLoadPortLikeCpp, RepresentedGroupStartupLoadStageLikeCpp,
    };

    struct FixedGroupStartupPortLikeCpp(RepresentedGroupStartupLoadOutcomeLikeCpp);

    impl RepresentedGroupStartupLoadPortLikeCpp for FixedGroupStartupPortLikeCpp {
        fn load_represented_groups_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, RepresentedGroupStartupLoadOutcomeLikeCpp> {
            let outcome = self.0.clone();
            Box::pin(async move { outcome })
        }
    }

    #[tokio::test]
    async fn typed_empty_group_startup_rows_materialize_an_empty_registry() {
        let port =
            FixedGroupStartupPortLikeCpp(RepresentedGroupStartupLoadOutcomeLikeCpp::Loaded {
                characters: Vec::new(),
                groups: Vec::new(),
                members: Vec::new(),
            });
        let registry = GroupRegistry::new();
        let summary = load_groups_from_character_database_like_cpp(
            &port,
            &registry,
            &wow_data::DifficultyStore::from_ids([]),
        )
        .await
        .unwrap();
        assert_eq!(summary, GroupLoadSummaryLikeCpp::default());
    }

    #[tokio::test]
    async fn typed_group_startup_failure_never_materializes_partial_state() {
        let port =
            FixedGroupStartupPortLikeCpp(RepresentedGroupStartupLoadOutcomeLikeCpp::Failed {
                stage: RepresentedGroupStartupLoadStageLikeCpp::Groups,
                reason: "query failed".to_owned(),
            });
        let registry = GroupRegistry::new();
        let error = load_groups_from_character_database_like_cpp(
            &port,
            &registry,
            &wow_data::DifficultyStore::from_ids([]),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("Groups: query failed"));
        assert!(registry.snapshots().is_empty());
    }
}
