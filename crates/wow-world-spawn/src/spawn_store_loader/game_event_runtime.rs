//! Delegation bridge from `CanonicalSpawnMetadataLikeCpp` to `wow_game_events::GameEventMgrLikeCpp`
//! plus the creature runtime row model/equip baseline mutation that crosses spawn metadata.

use super::*;

impl CanonicalSpawnMetadataLikeCpp {
    pub fn clear_active_game_events_like_cpp(&mut self) {
        self.game_event_mgr.clear_active_game_events_like_cpp();
    }

    pub fn represented_handle_game_event_quest_complete_like_cpp(
        &mut self,
        quest_id: u32,
        current_time_secs: u64,
    ) -> GameEventQuestCompleteOutcomeLikeCpp {
        self.game_event_mgr
            .represented_handle_game_event_quest_complete_like_cpp(quest_id, current_time_secs)
    }

    pub fn represented_update_game_event_condition_progress_like_cpp(
        &mut self,
        event_id: u16,
        condition_id: u32,
        num: f32,
        current_time_secs: u64,
    ) -> GameEventConditionProgressOutcomeLikeCpp {
        self.game_event_mgr
            .represented_update_game_event_condition_progress_like_cpp(
                event_id,
                condition_id,
                num,
                current_time_secs,
            )
    }

    pub fn start_game_event_like_cpp(
        &mut self,
        event_id: u16,
        overwrite: bool,
        current_time_secs: u64,
        world_conditions_met: bool,
    ) -> GameEventStartOutcomeLikeCpp {
        self.game_event_mgr.start_game_event_like_cpp(
            event_id,
            overwrite,
            current_time_secs,
            world_conditions_met,
        )
    }

    pub fn stop_game_event_like_cpp(
        &mut self,
        event_id: u16,
        overwrite: bool,
        current_time_secs: u64,
    ) -> GameEventStopOutcomeLikeCpp {
        self.game_event_mgr
            .stop_game_event_like_cpp(event_id, overwrite, current_time_secs)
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
        self.game_event_mgr.update_game_events_like_cpp(
            current_time_secs,
            is_system_init,
            world_conditions_met,
        )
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
        self.game_event_mgr
            .update_game_events_with_catalog_conditions_like_cpp(current_time_secs, is_system_init)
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
