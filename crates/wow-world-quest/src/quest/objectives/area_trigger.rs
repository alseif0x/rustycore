// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Area-trigger quest objective credit and `Player::AreaExploredOrEventHappens`.
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `WorldSession::HandleAreaTriggerOpcode` (`MiscHandler.cpp:512-555`)
//! - `Player::AreaExploredOrEventHappens` (`Player.cpp:16020-16038`)

use std::sync::Arc;

use wow_constants::quest::{
    QUEST_FLAGS_COMPLETION_AREA_TRIGGER_LIKE_CPP, QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP,
    QUEST_OBJECTIVE_FLAG_HIDE_CREDIT_MSG_LIKE_CPP, QUEST_STATUS_FAILED_LIKE_CPP,
    QUEST_STATUS_INCOMPLETE_LIKE_CPP,
};
use wow_packet::packets::quest::{QuestUpdateAddCreditSimple, QuestUpdateComplete};

use super::QuestObjectiveProgressCx;
use crate::quest::objective_progress::{
    MAX_QUEST_LOG_SIZE_LIKE_CPP, current_quest_gameplay_snapshot_like_cpp,
    mark_quest_explored_like_cpp, should_mark_quest_status_default_like_cpp,
    update_objective_count_like_cpp,
};

impl QuestObjectiveProgressCx<'_, '_> {
    /// C++ `Player::AreaExploredOrEventHappens` (`Player.cpp:16020-16038`):
    /// marks an active non-failed quest explored, sends `SMSG_QUEST_UPDATE_COMPLETE`,
    /// and completes the quest if all objectives are now satisfied.
    pub async fn area_explored_or_event_happens_like_cpp(&mut self, quest_id: u32) -> bool {
        if quest_id == 0 {
            return false;
        }
        let Some(store) = self.reward.catalogs.quests.store.as_ref().map(Arc::clone) else {
            return false;
        };
        let Some(quest) = store.get(quest_id).cloned() else {
            return false;
        };

        let mark_default = should_mark_quest_status_default_like_cpp(
            &quest,
            self.reward.config.quest_ignore_auto_complete_like_cpp,
        );
        let explored_changed = {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            mark_quest_explored_like_cpp(
                &owner,
                self.reward.quest_state,
                quest_id,
                QUEST_STATUS_FAILED_LIKE_CPP,
                mark_default,
                self.reward.world_test_consumer,
            )
        };
        if explored_changed {
            let _ = self
                .reward
                .send_packet_like_cpp(&QuestUpdateComplete { quest_id });
        }

        let completed = self
            .complete_represented_quest_after_add_like_cpp(&quest)
            .await;
        if explored_changed || completed {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            self.sync_player_registry_state_like_cpp(&owner);
        }
        explored_changed || completed
    }

    /// C++ `WorldSession::HandleAreaTriggerOpcode` (`MiscHandler.cpp:512-555`):
    /// advances matching `QUEST_OBJECTIVE_AREATRIGGER` objectives (`ObjectID == -1`
    /// or `ObjectID == trigger_id`), runs `AreaExploredOrEventHappens` for
    /// `QUEST_FLAGS_COMPLETION_AREA_TRIGGER`, completes eligible quests, and
    /// refreshes visible gameobject/interaction state when completion state changes.
    pub async fn handle_area_trigger_quest_explore_like_cpp(&mut self, trigger_id: u32) -> bool {
        let Some(store) = self.reward.catalogs.quests.store.as_ref().map(Arc::clone) else {
            return false;
        };

        let mut quest_ids = std::collections::BTreeSet::new();
        if let Some(at_quests) = self
            .reward
            .catalogs
            .quests
            .area_trigger_store
            .as_deref()
            .and_then(|s| s.quests_for_area_trigger_like_cpp(trigger_id))
        {
            quest_ids.extend(at_quests.iter().copied());
        }
        let trigger_id_i32 = i32::try_from(trigger_id).unwrap_or(i32::MAX);
        for objective in store.objectives_like_cpp() {
            if objective.obj_type == QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP
                && objective.object_id == trigger_id_i32
            {
                quest_ids.insert(objective.quest_id);
            }
        }
        if quest_ids.is_empty() {
            return false;
        }

        let mut any_objective_changed_completion_state = false;
        let mut any_changed = false;

        for quest_id in quest_ids {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };

            let status_snapshot = {
                let owner = self.reward.player.quest_objective_access_like_cpp();
                current_quest_gameplay_snapshot_like_cpp(
                    &owner,
                    self.reward.quest_state,
                    self.reward.world_test_consumer,
                )
                .and_then(|state| state.statuses_like_cpp().get(&quest_id).cloned())
            };
            let Some(status) = status_snapshot else {
                continue;
            };
            if status.slot >= MAX_QUEST_LOG_SIZE_LIKE_CPP
                || status.status != QUEST_STATUS_INCOMPLETE_LIKE_CPP
            {
                continue;
            }

            let objective_rules = quest.objective_rules_like_cpp();
            let trigger_id_i32 = i32::try_from(trigger_id).unwrap_or(i32::MAX);
            for (objective_index, obj) in quest.objectives.iter().enumerate() {
                if obj.obj_type != QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP {
                    continue;
                }
                if !wow_entities::represented_quest_objective_completable_like_cpp(
                    &status,
                    &objective_rules,
                    objective_index,
                ) {
                    continue;
                }
                let Ok(storage_idx) = usize::try_from(obj.storage_index) else {
                    continue;
                };
                let required = obj.amount.max(1);
                let current_count = status
                    .objective_counts
                    .get(storage_idx)
                    .copied()
                    .unwrap_or(0);
                if current_count >= required {
                    continue;
                }
                if obj.object_id != -1 && obj.object_id != trigger_id_i32 {
                    continue;
                }

                let updated = {
                    let owner = self.reward.player.quest_objective_access_like_cpp();
                    update_objective_count_like_cpp(
                        &owner,
                        self.reward.quest_state,
                        quest_id,
                        storage_idx,
                        1,
                        1,
                        self.reward.world_test_consumer,
                    )
                };
                if updated.is_some() {
                    if (obj.flags & QUEST_OBJECTIVE_FLAG_HIDE_CREDIT_MSG_LIKE_CPP) == 0 {
                        let _ = self
                            .reward
                            .send_packet_like_cpp(&QuestUpdateAddCreditSimple {
                                quest_id,
                                object_id: obj.object_id,
                                objective_type: obj.obj_type,
                            });
                    }
                    any_objective_changed_completion_state = true;
                    any_changed = true;
                    let deferred = {
                        let owner = self.reward.player.quest_objective_access_like_cpp();
                        super::context::apply_objective_completion_effect_like_cpp(
                            self.reward.quest_state,
                            &owner,
                            self.reward.catalogs.maps.store.as_deref(),
                            &store,
                            quest_id,
                            obj.id,
                            any_objective_changed_completion_state,
                            &mut self.update_phase_shift,
                            &mut self.update_zone_auras,
                        )
                    };
                    if let Some(deferred) = deferred {
                        self.deferred_completion_spell = Some(deferred);
                        return true;
                    }
                }
                break;
            }

            if (quest.flags & QUEST_FLAGS_COMPLETION_AREA_TRIGGER_LIKE_CPP) != 0 {
                if self.area_explored_or_event_happens_like_cpp(quest_id).await {
                    any_changed = true;
                }
            }

            if self
                .complete_represented_quest_after_add_like_cpp(&quest)
                .await
            {
                any_changed = true;
            }
        }

        if any_objective_changed_completion_state {
            let _ = self.update_visible_gameobjects_or_spell_clicks_like_cpp();
            self.completion_state_refreshed = true;
        }
        if any_changed {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            self.sync_player_registry_state_like_cpp(&owner);
        }
        any_changed
    }
}
