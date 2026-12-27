//! Delegation bridge from `CanonicalSpawnMetadataLikeCpp` to `wow_game_events::GameEventMgrLikeCpp`
//! plus the creature runtime row model/equip baseline mutation that crosses spawn metadata.

use super::*;

impl CanonicalSpawnMetadataLikeCpp {
    pub(crate) fn sync_active_npc_flag_snapshot_like_cpp(&self) {
        let masks = self.game_event_mgr.active_npc_flags_map_like_cpp();
        if let Ok(mut guard) = self.active_npc_flag_snapshot.write() {
            *guard = masks;
        }
    }

    pub fn clear_active_game_events_like_cpp(&mut self) {
        self.game_event_mgr.clear_active_game_events_like_cpp();
        self.sync_active_npc_flag_snapshot_like_cpp();
    }

    pub fn with_game_event_arena_seasons_like_cpp(
        mut self,
        arena_seasons: BTreeMap<u8, u16>,
    ) -> Self {
        self.game_event_mgr
            .set_game_event_arena_seasons_like_cpp(arena_seasons);
        self
    }

    pub fn start_arena_season_like_cpp(
        &mut self,
        season: u8,
        current_time_secs: u64,
    ) -> Option<GameEventStartOutcomeLikeCpp> {
        let out = self
            .game_event_mgr
            .start_arena_season_like_cpp(season, current_time_secs);
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    /// C++ `World::SetInitialWorldSettings` (`World.cpp:2440-2458`):
    /// runs `GameEventMgr::StartSystem()` followed immediately by
    /// `GameEventMgr::StartArenaSeason()`, merging any newly-activated arena
    /// season event into `outcome.start_outcomes` so callers apply its live side
    /// effects in one pass.
    pub fn start_system_and_arena_season_like_cpp(
        &mut self,
        current_time_secs: u64,
        arena_season: u8,
    ) -> GameEventUpdateOutcomeLikeCpp {
        self.clear_active_game_events_like_cpp();
        let mut outcome =
            self.update_game_events_with_catalog_conditions_like_cpp(current_time_secs, false);
        if let Some(arena_outcome) =
            self.start_arena_season_like_cpp(arena_season, current_time_secs)
        {
            outcome.start_outcomes.push(arena_outcome);
        }
        outcome
    }

    /// C++ `GameEventMgr::GetNPCFlag(Creature*)` (`GameEventMgr.cpp:920-935`).
    #[must_use]
    pub fn active_game_event_npc_flags_for_spawn_like_cpp(&self, spawn_id: SpawnId) -> u64 {
        self.game_event_mgr
            .active_npc_flags_for_spawn_like_cpp(spawn_id)
    }

    /// Active `game_event_{creature,gameobject}_quest` starter quest IDs for a giver entry.
    #[must_use]
    pub fn active_game_event_quest_ids_for_giver_like_cpp(
        &self,
        is_gameobject: bool,
        giver_entry: u32,
    ) -> Vec<u32> {
        let records = if is_gameobject {
            self.game_event_mgr
                .game_event_active_gameobject_quest_relations_like_cpp(giver_entry)
        } else {
            self.game_event_mgr
                .game_event_active_creature_quest_relations_like_cpp(giver_entry)
        };
        records.iter().map(|r| r.quest_id).collect()
    }

    pub fn represented_handle_game_event_quest_complete_like_cpp(
        &mut self,
        quest_id: u32,
        current_time_secs: u64,
    ) -> GameEventQuestCompleteOutcomeLikeCpp {
        let out = self
            .game_event_mgr
            .represented_handle_game_event_quest_complete_like_cpp(quest_id, current_time_secs);
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    pub fn represented_update_game_event_condition_progress_like_cpp(
        &mut self,
        event_id: u16,
        condition_id: u32,
        num: f32,
        current_time_secs: u64,
    ) -> GameEventConditionProgressOutcomeLikeCpp {
        let out = self
            .game_event_mgr
            .represented_update_game_event_condition_progress_like_cpp(
                event_id,
                condition_id,
                num,
                current_time_secs,
            );
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    pub fn start_game_event_like_cpp(
        &mut self,
        event_id: u16,
        overwrite: bool,
        current_time_secs: u64,
        world_conditions_met: bool,
    ) -> GameEventStartOutcomeLikeCpp {
        let out = self.game_event_mgr.start_game_event_like_cpp(
            event_id,
            overwrite,
            current_time_secs,
            world_conditions_met,
        );
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    pub fn stop_game_event_like_cpp(
        &mut self,
        event_id: u16,
        overwrite: bool,
        current_time_secs: u64,
    ) -> GameEventStopOutcomeLikeCpp {
        let out =
            self.game_event_mgr
                .stop_game_event_like_cpp(event_id, overwrite, current_time_secs);
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    pub fn update_game_events_like_cpp<F>(
        &mut self,
        current_time_secs: u64,
        is_system_init: bool,
        world_conditions_met: F,
    ) -> GameEventUpdateOutcomeLikeCpp
    where
        F: FnMut(u16) -> bool,
    {
        let out = self.game_event_mgr.update_game_events_like_cpp(
            current_time_secs,
            is_system_init,
            world_conditions_met,
        );
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    #[must_use]
    pub fn are_world_event_conditions_met_like_cpp(&self, event_id: u16) -> bool {
        self.game_event_mgr
            .are_world_event_conditions_met_like_cpp(event_id)
    }

    pub fn update_game_events_with_catalog_conditions_like_cpp(
        &mut self,
        current_time_secs: u64,
        is_system_init: bool,
    ) -> GameEventUpdateOutcomeLikeCpp {
        let out = self
            .game_event_mgr
            .update_game_events_with_catalog_conditions_like_cpp(current_time_secs, is_system_init);
        self.sync_active_npc_flag_snapshot_like_cpp();
        out
    }

    #[allow(dead_code)]
    pub fn game_event_like_cpp(&self, event_id: u16) -> Option<&GameEventDataLikeCpp> {
        self.game_event_mgr.game_event_like_cpp(event_id)
    }

    pub fn game_event_last_start_time_like_cpp(
        &self,
        event_id: u16,
        current_time_secs: u64,
    ) -> u64 {
        self.game_event_mgr
            .game_event_last_start_time_like_cpp(event_id, current_time_secs)
    }

    pub fn next_check_game_event_like_cpp(
        &self,
        event_id: u16,
        current_time_secs: u64,
    ) -> wow_game_events::GameEventNextCheckOutcomeLikeCpp {
        self.game_event_mgr
            .game_events_like_cpp()
            .next_check_like_cpp(event_id, current_time_secs)
    }

    #[must_use]
    pub fn active_game_event_world_states_like_cpp(&self) -> Vec<(i32, i32)> {
        wow_game_events::collect_active_game_event_world_states_like_cpp(&self.game_event_mgr)
    }

    #[must_use]
    pub fn game_event_world_state_updates_like_cpp(&self, event_id: u16) -> Vec<(i32, i32)> {
        wow_game_events::build_game_event_condition_world_state_updates_like_cpp(
            self.game_event_mgr.game_events_like_cpp(),
            event_id,
        )
    }

    #[must_use]
    pub fn active_game_event_descriptions_like_cpp(&self) -> Vec<(u16, String)> {
        self.game_event_active_set_like_cpp()
            .active_event_ids_like_cpp()
            .filter_map(|id| {
                self.game_event_like_cpp(id)
                    .map(|e| (id, e.description.clone()))
            })
            .collect()
    }

    pub fn manual_start_game_event_outcome_like_cpp(
        &mut self,
        event_id: u16,
        now_unix: u64,
    ) -> Result<(String, GameEventUpdateOutcomeLikeCpp), bool> {
        let Some(desc) = self
            .game_event_like_cpp(event_id)
            .map(|e| e.description.clone())
        else {
            return Err(false);
        };
        if self
            .game_event_active_set_like_cpp()
            .is_active_event_like_cpp(event_id)
        {
            return Err(true);
        }
        let met = self.are_world_event_conditions_met_like_cpp(event_id);
        let out = self.start_game_event_like_cpp(event_id, true, now_unix, met);
        if matches!(out, GameEventStartOutcomeLikeCpp::Started(_)) {
            Ok((
                desc,
                GameEventUpdateOutcomeLikeCpp {
                    current_time_secs: now_unix,
                    start_outcomes: vec![out],
                    ..Default::default()
                },
            ))
        } else {
            Err(false)
        }
    }

    pub fn manual_stop_game_event_outcome_like_cpp(
        &mut self,
        event_id: u16,
        now_unix: u64,
    ) -> Result<(String, GameEventUpdateOutcomeLikeCpp), bool> {
        let Some(desc) = self
            .game_event_like_cpp(event_id)
            .map(|e| e.description.clone())
        else {
            return Err(false);
        };
        if !self
            .game_event_active_set_like_cpp()
            .is_active_event_like_cpp(event_id)
        {
            return Err(true);
        }
        let out = self.stop_game_event_like_cpp(event_id, true, now_unix);
        if matches!(out, GameEventStopOutcomeLikeCpp::Stopped(_)) {
            Ok((
                desc,
                GameEventUpdateOutcomeLikeCpp {
                    current_time_secs: now_unix,
                    stop_outcomes: vec![out],
                    ..Default::default()
                },
            ))
        } else {
            Err(true)
        }
    }

    pub fn game_event_pool_ids_like_cpp(&self, event_id: i16) -> Option<&[u32]> {
        self.game_event_mgr.game_event_pool_ids_like_cpp(event_id)
    }

    pub fn game_event_creature_guids_like_cpp(&self, event_id: i16) -> Option<&[SpawnId]> {
        self.game_event_mgr
            .game_event_creature_guids_like_cpp(event_id)
    }

    pub fn game_event_gameobject_guids_like_cpp(&self, event_id: i16) -> Option<&[SpawnId]> {
        self.game_event_mgr
            .game_event_gameobject_guids_like_cpp(event_id)
    }

    pub fn game_event_model_equip_like_cpp(
        &self,
        event_id: u16,
    ) -> Option<&[GameEventModelEquipRecordLikeCpp]> {
        self.game_event_mgr
            .game_event_model_equip_like_cpp(event_id)
    }

    #[allow(dead_code)]
    pub fn game_event_npc_flags_like_cpp(
        &self,
        event_id: u16,
    ) -> Option<&[GameEventNpcFlagRecordLikeCpp]> {
        self.game_event_mgr.game_event_npc_flags_like_cpp(event_id)
    }

    #[allow(dead_code)]
    pub fn game_event_creature_quests_like_cpp(
        &self,
        event_id: u16,
    ) -> Option<&[GameEventQuestRelationRecordLikeCpp]> {
        self.game_event_mgr
            .game_event_creature_quests_like_cpp(event_id)
    }

    #[allow(dead_code)]
    pub fn game_event_gameobject_quests_like_cpp(
        &self,
        event_id: u16,
    ) -> Option<&[GameEventQuestRelationRecordLikeCpp]> {
        self.game_event_mgr
            .game_event_gameobject_quests_like_cpp(event_id)
    }

    #[allow(dead_code)]
    pub fn game_event_npc_vendors_like_cpp(
        &self,
        event_id: u16,
    ) -> Option<&[GameEventNpcVendorRecordLikeCpp]> {
        self.game_event_mgr
            .game_event_npc_vendors_like_cpp(event_id)
    }

    #[allow(dead_code)]
    pub fn game_event_npc_vendor_records_for_entry_like_cpp(
        &self,
        event_id: u16,
        entry: u32,
    ) -> Option<Vec<&GameEventNpcVendorRecordLikeCpp>> {
        self.game_event_mgr
            .game_event_npc_vendor_records_for_entry_like_cpp(event_id, entry)
    }

    pub fn game_event_active_npc_vendor_items_like_cpp(
        &self,
        entry: u32,
    ) -> &[GameEventNpcVendorRecordLikeCpp] {
        self.game_event_mgr
            .game_event_active_npc_vendor_items_like_cpp(entry)
    }

    pub fn game_event_active_creature_quest_relations_like_cpp(
        &self,
        giver_id: u32,
    ) -> &[GameEventQuestRelationRecordLikeCpp] {
        self.game_event_mgr
            .game_event_active_creature_quest_relations_like_cpp(giver_id)
    }

    pub fn game_event_active_gameobject_quest_relations_like_cpp(
        &self,
        giver_id: u32,
    ) -> &[GameEventQuestRelationRecordLikeCpp] {
        self.game_event_mgr
            .game_event_active_gameobject_quest_relations_like_cpp(giver_id)
    }

    pub fn update_game_event_quest_relation_cache_like_cpp(
        &mut self,
        event_id: u16,
        activate: bool,
    ) -> GameEventQuestRelationCacheUpdateSummaryLikeCpp {
        self.game_event_mgr
            .update_game_event_quest_relation_cache_like_cpp(event_id, activate)
    }

    pub fn update_game_event_npc_vendor_cache_like_cpp(
        &mut self,
        event_id: u16,
        activate: bool,
    ) -> GameEventNpcVendorCacheUpdateSummaryLikeCpp {
        self.game_event_mgr
            .update_game_event_npc_vendor_cache_like_cpp(event_id, activate)
    }

    #[allow(dead_code)]
    pub fn game_event_npc_flag_mask_like_cpp(
        &self,
        spawn_id: SpawnId,
        active_event_ids: &[u16],
    ) -> u64 {
        self.game_event_mgr
            .game_event_npc_flag_mask_like_cpp(spawn_id, active_event_ids)
    }

    pub fn change_game_event_model_equip_baseline_like_cpp(
        &mut self,
        event_id: u16,
        activate: bool,
    ) -> GameEventModelEquipBaselineChangeSummaryLikeCpp {
        let mut summary = GameEventModelEquipBaselineChangeSummaryLikeCpp {
            event_id,
            activate,
            ..GameEventModelEquipBaselineChangeSummaryLikeCpp::default()
        };

        let Some(records) = self
            .game_event_mgr
            .game_event_model_equip_records_mut_like_cpp(event_id)
        else {
            summary.missing_event_bucket = true;
            return summary;
        };
        summary.records_seen = records.len();

        for record in records {
            if self
                .spawn_store
                .spawn_data(SpawnObjectType::Creature, record.spawn_id)
                .is_none()
            {
                summary.missing_spawn_metadata += 1;
                summary.record_outcomes.push(
                    GameEventModelEquipBaselineRecordOutcomeLikeCpp::MissingSpawnMetadata {
                        spawn_id: record.spawn_id,
                    },
                );
                continue;
            }

            let Some(row) = self.creature_runtime_rows.get_mut(&record.spawn_id) else {
                summary.missing_creature_runtime_rows += 1;
                summary.record_outcomes.push(
                    GameEventModelEquipBaselineRecordOutcomeLikeCpp::MissingCreatureRuntimeRow {
                        spawn_id: record.spawn_id,
                    },
                );
                continue;
            };

            if activate {
                record.model_id_prev = row.model_id;
                record.equipment_id_prev = u8::try_from(row.equipment_id).unwrap_or(0);
                row.model_id = record.model_id;
                row.equipment_id = i8::try_from(record.equipment_id).unwrap_or(i8::MAX);
            } else {
                row.model_id = record.model_id_prev;
                row.equipment_id = i8::try_from(record.equipment_id_prev).unwrap_or(i8::MAX);
            }

            summary.records_applied += 1;
            summary.record_outcomes.push(
                GameEventModelEquipBaselineRecordOutcomeLikeCpp::Applied {
                    spawn_id: record.spawn_id,
                    model_id_prev: record.model_id_prev,
                    equipment_id_prev: record.equipment_id_prev,
                    model_id_after: row.model_id,
                    equipment_id_after: u8::try_from(row.equipment_id).unwrap_or(0),
                },
            );
        }

        summary
    }
}

/// Install the process-wide `GameEventMgr::GetNPCFlag` hook backed by the shared
/// `CanonicalSpawnMetadataLikeCpp` authority so newly spawned creatures include
/// active `game_event_npcflag` bits (`GameEventMgr.cpp:920-935`).
///
/// Uses `try_lock()` with an independent lock-ordered `RwLock` snapshot so
/// grid-load paths that already hold `CanonicalSpawnMetadataLikeCpp` never
/// self-deadlock on re-entrant hook reads.
pub fn install_global_game_event_npc_flag_hook_like_cpp(
    shared: &std::sync::Arc<std::sync::Mutex<CanonicalSpawnMetadataLikeCpp>>,
) {
    let snapshot = match shared.lock() {
        Ok(meta) => {
            meta.sync_active_npc_flag_snapshot_like_cpp();
            std::sync::Arc::clone(&meta.active_npc_flag_snapshot)
        }
        Err(_) => return,
    };
    let shared = std::sync::Arc::clone(shared);
    wow_game_events::install_global_game_event_npc_flag_hook_like_cpp(Some(std::sync::Arc::new(
        move |spawn_id| match shared.try_lock() {
            Ok(meta) => meta.active_game_event_npc_flags_for_spawn_like_cpp(spawn_id),
            Err(_) => snapshot
                .read()
                .ok()
                .and_then(|masks| masks.get(&spawn_id).copied())
                .unwrap_or(0),
        },
    )));
}
