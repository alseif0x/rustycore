// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Money, currency, and reputation quest-objective progress handlers.

use super::{QuestObjectiveProgressCx, context};
use crate::quest::objective_progress::{
    current_quest_gameplay_snapshot_like_cpp, invalidate_player_quest_status_authority_like_cpp,
    mark_quest_incomplete_if_complete_like_cpp,
};

impl<'cx, 'session> QuestObjectiveProgressCx<'cx, 'session> {
    pub(super) async fn update_money_quest_objective_progress_like_cpp(
        &mut self,
        old_money: u64,
        new_money: u64,
    ) {
        let mut owner = self.reward.player.quest_objective_access_like_cpp();
        invalidate_player_quest_status_authority_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        );

        let Some(store) = self.reward.catalogs.quests.store.clone() else {
            return;
        };
        let old_money = old_money.min(i64::MAX as u64) as i64;
        let new_money_i64 = new_money.min(i64::MAX as u64) as i64;
        let Some(quests) = current_quest_gameplay_snapshot_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        ) else {
            return;
        };
        let map_difficulty = owner.current_map_difficulty_id_like_cpp();
        let in_raid_group = owner.current_player_is_in_raid_group_like_cpp();
        let matching = wow_entities::plan_threshold_quest_objective_changes_like_cpp(
            quests.statuses_like_cpp(),
            |id| {
                let quest = store.get(id)?;
                (!in_raid_group
                    || quest.allows_objective_progress_in_raid_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_MONEY_LIKE_CPP,
                        map_difficulty,
                        self.reward.config.quest_ignore_raid_like_cpp,
                    ))
                .then(|| quest.objective_rules_like_cpp())
            },
            wow_constants::quest::QUEST_OBJECTIVE_MONEY_LIKE_CPP,
            0,
            old_money,
            new_money_i64,
            false,
        );
        let mut quests_to_complete = Vec::new();
        let mut any_objective_changed_completion_state = false;
        for change in matching {
            let quest_id = change.quest_id;
            let objective_id = change.objective_id;
            let required = change.required;
            let objective_was_complete = change.objective_was_complete;
            let objective_is_now_complete = change.objective_is_now_complete;
            let objective_flags = change.objective_flags;
            if objective_was_complete != objective_is_now_complete {
                any_objective_changed_completion_state = true;
            }
            tracing::debug!(
                account = owner.account_id_like_cpp(),
                quest_id,
                old_money,
                new_money = new_money_i64,
                required,
                objective_was_complete,
                objective_is_now_complete,
                "Quest money objective progress"
            );

            if objective_is_now_complete {
                if let Some(deferred) = context::apply_objective_completion_effect_like_cpp(
                    self.reward.quest_state,
                    &owner,
                    self.reward.catalogs.maps.store.as_deref(),
                    &store,
                    quest_id,
                    objective_id,
                    any_objective_changed_completion_state,
                    &mut self.update_phase_shift,
                    &mut self.update_zone_auras,
                ) {
                    if !quests_to_complete.is_empty() {
                        drop(owner);
                        let _ = self
                            .complete_represented_quests_after_objective_inline_like_cpp(
                                &store,
                                &mut quests_to_complete,
                            )
                            .await;
                    }
                    self.deferred_completion_spell = Some(deferred);
                    return;
                }
                if let (Some(quest), Some(quests)) = (
                    store.get(quest_id),
                    current_quest_gameplay_snapshot_like_cpp(
                        &owner,
                        self.reward.quest_state,
                        self.reward.world_test_consumer,
                    ),
                ) {
                    let rewarded = quests.rewarded_quest_ids_like_cpp().contains(&quest_id);
                    if quests
                        .statuses_like_cpp()
                        .get(&quest_id)
                        .is_some_and(|status| {
                            wow_entities::represented_can_complete_quest_after_objective_like_cpp(
                                status,
                                &quest.objective_rules_like_cpp(),
                                objective_id,
                                rewarded,
                            )
                        })
                    {
                        quests_to_complete.push((quest_id, objective_id));
                    }
                }
            } else if objective_was_complete
                && (objective_flags & wow_constants::quest::QUEST_OBJECTIVE_FLAG_OPTIONAL_LIKE_CPP)
                    == 0
            {
                mark_quest_incomplete_if_complete_like_cpp(
                    &owner,
                    self.reward.quest_state,
                    quest_id,
                    wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                    wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                    store.get(quest_id).is_some_and(|quest| {
                        crate::quest::objective_progress::should_mark_quest_status_default_like_cpp(
                            quest,
                            self.reward.config.quest_ignore_auto_complete_like_cpp,
                        )
                    }),
                    self.reward.world_test_consumer,
                );
            }
            if !quests_to_complete.is_empty() {
                drop(owner);
                let _ = self
                    .complete_represented_quests_after_objective_inline_like_cpp(
                        &store,
                        &mut quests_to_complete,
                    )
                    .await;
                owner = self.reward.player.quest_objective_access_like_cpp();
            }
        }

        drop(owner);
        for (quest_id, objective_id) in quests_to_complete {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };
            if self
                .complete_represented_quest_after_objective_like_cpp(&quest, objective_id)
                .await
            {
                let owner = self.reward.player.quest_objective_access_like_cpp();
                tracing::info!(
                    account = owner.account_id_like_cpp(),
                    quest_id,
                    "Quest objectives complete"
                );
            }
        }
        if any_objective_changed_completion_state {
            let _ = self.update_visible_gameobjects_or_spell_clicks_like_cpp();
            self.completion_state_refreshed = true;
        }
        let owner = self.reward.player.quest_objective_access_like_cpp();
        self.sync_player_registry_state_like_cpp(&owner);
    }

    pub(super) async fn update_currency_quest_objective_progress_like_cpp(
        &mut self,
        currency_id: u32,
        change: i32,
    ) {
        let mut owner = self.reward.player.quest_objective_access_like_cpp();
        invalidate_player_quest_status_authority_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        );

        let Some(store) = self.reward.catalogs.quests.store.clone() else {
            return;
        };
        let Some(current_quantity) = self
            .reward
            .inventory
            .player_currency_quantity_with_access_like_cpp(
                &self.reward.player.currency_like_cpp(),
                currency_id,
            )
            .map(i64::from)
        else {
            return;
        };
        let object_id = i32::try_from(currency_id).unwrap_or(i32::MAX);
        let Some(quests) = current_quest_gameplay_snapshot_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        ) else {
            return;
        };
        let map_difficulty = owner.current_map_difficulty_id_like_cpp();
        let in_raid_group = owner.current_player_is_in_raid_group_like_cpp();
        let matching = wow_entities::plan_threshold_quest_objective_changes_like_cpp(
            quests.statuses_like_cpp(),
            |id| {
                let quest = store.get(id)?;
                (!in_raid_group
                    || quest.allows_objective_progress_in_raid_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_CURRENCY_LIKE_CPP,
                        map_difficulty,
                        self.reward.config.quest_ignore_raid_like_cpp,
                    ))
                .then(|| quest.objective_rules_like_cpp())
            },
            wow_constants::quest::QUEST_OBJECTIVE_CURRENCY_LIKE_CPP,
            object_id,
            current_quantity,
            current_quantity.saturating_add(i64::from(change)),
            false,
        );

        let mut quests_to_complete = Vec::new();
        let mut any_objective_changed_completion_state = false;
        for change in matching {
            let quest_id = change.quest_id;
            let objective_id = change.objective_id;
            let required = change.required;
            let objective_was_complete = change.objective_was_complete;
            let objective_is_now_complete = change.objective_is_now_complete;
            let objective_flags = change.objective_flags;
            if objective_was_complete != objective_is_now_complete {
                any_objective_changed_completion_state = true;
            }
            tracing::debug!(
                account = owner.account_id_like_cpp(),
                quest_id,
                currency_id,
                current_quantity,
                change = ?change,
                required,
                objective_was_complete,
                objective_is_now_complete,
                "Quest currency objective progress"
            );
            if objective_is_now_complete {
                if let Some(deferred) = context::apply_objective_completion_effect_like_cpp(
                    self.reward.quest_state,
                    &owner,
                    self.reward.catalogs.maps.store.as_deref(),
                    &store,
                    quest_id,
                    objective_id,
                    any_objective_changed_completion_state,
                    &mut self.update_phase_shift,
                    &mut self.update_zone_auras,
                ) {
                    if !quests_to_complete.is_empty() {
                        drop(owner);
                        let _ = self
                            .complete_represented_quests_after_objective_inline_like_cpp(
                                &store,
                                &mut quests_to_complete,
                            )
                            .await;
                    }
                    self.deferred_completion_spell = Some(deferred);
                    return;
                }
                if let (Some(quest), Some(quests)) = (
                    store.get(quest_id),
                    current_quest_gameplay_snapshot_like_cpp(
                        &owner,
                        self.reward.quest_state,
                        self.reward.world_test_consumer,
                    ),
                ) {
                    let rewarded = quests.rewarded_quest_ids_like_cpp().contains(&quest_id);
                    if quests
                        .statuses_like_cpp()
                        .get(&quest_id)
                        .is_some_and(|status| {
                            wow_entities::represented_can_complete_quest_after_objective_like_cpp(
                                status,
                                &quest.objective_rules_like_cpp(),
                                objective_id,
                                rewarded,
                            )
                        })
                    {
                        quests_to_complete.push((quest_id, objective_id));
                    }
                }
            } else if objective_was_complete
                && (objective_flags & wow_constants::quest::QUEST_OBJECTIVE_FLAG_OPTIONAL_LIKE_CPP)
                    == 0
            {
                mark_quest_incomplete_if_complete_like_cpp(
                    &owner,
                    self.reward.quest_state,
                    quest_id,
                    wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                    wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                    store.get(quest_id).is_some_and(|quest| {
                        crate::quest::objective_progress::should_mark_quest_status_default_like_cpp(
                            quest,
                            self.reward.config.quest_ignore_auto_complete_like_cpp,
                        )
                    }),
                    self.reward.world_test_consumer,
                );
            }
            if !quests_to_complete.is_empty() {
                drop(owner);
                let _ = self
                    .complete_represented_quests_after_objective_inline_like_cpp(
                        &store,
                        &mut quests_to_complete,
                    )
                    .await;
                owner = self.reward.player.quest_objective_access_like_cpp();
            }
        }

        drop(owner);
        for (quest_id, objective_id) in quests_to_complete {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };
            if self
                .complete_represented_quest_after_objective_like_cpp(&quest, objective_id)
                .await
            {
                let owner = self.reward.player.quest_objective_access_like_cpp();
                tracing::info!(
                    account = owner.account_id_like_cpp(),
                    quest_id,
                    "Quest objectives complete"
                );
            }
        }
        if any_objective_changed_completion_state {
            let _ = self.update_visible_gameobjects_or_spell_clicks_like_cpp();
            self.completion_state_refreshed = true;
        }
        let owner = self.reward.player.quest_objective_access_like_cpp();
        self.sync_player_registry_state_like_cpp(&owner);
    }

    pub(super) async fn update_reputation_quest_objective_progress_like_cpp(
        &mut self,
        objective_type: u8,
        faction_id: u32,
        change: i32,
    ) {
        let mut owner = self.reward.player.quest_objective_access_like_cpp();
        invalidate_player_quest_status_authority_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        );

        let Some(store) = self.reward.catalogs.quests.store.clone() else {
            return;
        };
        let Some(faction_store) = self.reward.catalogs.factions.store.as_ref() else {
            return;
        };
        let Some(faction_entry) = faction_store.get(faction_id) else {
            return;
        };

        // Read identity before consulting ReputationMgr, whose canonical read
        // re-enters the selected Player owner.
        let player_race = self.reward.player.player_race_like_cpp();
        let player_class = self.reward.player.player_class_like_cpp();
        let Some(old_reputation) = self.reward.player.reputation_for_faction_like_cpp(
            faction_entry,
            player_race,
            player_class,
            #[cfg(any(test, feature = "test-fixtures"))]
            self.reputation_fixture.state_like_cpp(),
        ) else {
            return;
        };
        let new_reputation = old_reputation.saturating_add(change);
        let object_id = i32::try_from(faction_id).unwrap_or(i32::MAX);
        let Some(quests) = current_quest_gameplay_snapshot_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        ) else {
            return;
        };
        let map_difficulty = owner.current_map_difficulty_id_like_cpp();
        let in_raid_group = owner.current_player_is_in_raid_group_like_cpp();
        let matching = wow_entities::plan_threshold_quest_objective_changes_like_cpp(
            quests.statuses_like_cpp(),
            |id| {
                let quest = store.get(id)?;
                (!in_raid_group
                    || quest.allows_objective_progress_in_raid_like_cpp(
                        objective_type,
                        map_difficulty,
                        self.reward.config.quest_ignore_raid_like_cpp,
                    ))
                .then(|| quest.objective_rules_like_cpp())
            },
            objective_type,
            object_id,
            i64::from(old_reputation),
            i64::from(new_reputation),
            objective_type == wow_constants::quest::QUEST_OBJECTIVE_MAX_REPUTATION_LIKE_CPP,
        );

        let mut quests_to_complete = Vec::new();
        let mut any_objective_changed_completion_state = false;
        for change in matching {
            let quest_id = change.quest_id;
            let objective_id = change.objective_id;
            let required = change.required;
            let objective_was_complete = change.objective_was_complete;
            let objective_is_now_complete = change.objective_is_now_complete;
            let objective_flags = change.objective_flags;
            if objective_was_complete != objective_is_now_complete {
                any_objective_changed_completion_state = true;
            }
            tracing::debug!(
                account = owner.account_id_like_cpp(),
                quest_id,
                objective_type,
                faction_id,
                old_reputation,
                new_reputation,
                required,
                objective_was_complete,
                objective_is_now_complete,
                "Quest reputation objective progress"
            );
            if objective_is_now_complete {
                if let Some(deferred) = context::apply_objective_completion_effect_like_cpp(
                    self.reward.quest_state,
                    &owner,
                    self.reward.catalogs.maps.store.as_deref(),
                    &store,
                    quest_id,
                    objective_id,
                    any_objective_changed_completion_state,
                    &mut self.update_phase_shift,
                    &mut self.update_zone_auras,
                ) {
                    if !quests_to_complete.is_empty() {
                        drop(owner);
                        let _ = self
                            .complete_represented_quests_after_objective_inline_like_cpp(
                                &store,
                                &mut quests_to_complete,
                            )
                            .await;
                    }
                    self.deferred_completion_spell = Some(deferred);
                    return;
                }
                if let (Some(quest), Some(quests)) = (
                    store.get(quest_id),
                    current_quest_gameplay_snapshot_like_cpp(
                        &owner,
                        self.reward.quest_state,
                        self.reward.world_test_consumer,
                    ),
                ) {
                    let rewarded = quests.rewarded_quest_ids_like_cpp().contains(&quest_id);
                    if quests
                        .statuses_like_cpp()
                        .get(&quest_id)
                        .is_some_and(|status| {
                            wow_entities::represented_can_complete_quest_after_objective_like_cpp(
                                status,
                                &quest.objective_rules_like_cpp(),
                                objective_id,
                                rewarded,
                            )
                        })
                    {
                        quests_to_complete.push((quest_id, objective_id));
                    }
                }
            } else if objective_was_complete
                && (objective_flags & wow_constants::quest::QUEST_OBJECTIVE_FLAG_OPTIONAL_LIKE_CPP)
                    == 0
            {
                mark_quest_incomplete_if_complete_like_cpp(
                    &owner,
                    self.reward.quest_state,
                    quest_id,
                    wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                    wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                    store.get(quest_id).is_some_and(|quest| {
                        crate::quest::objective_progress::should_mark_quest_status_default_like_cpp(
                            quest,
                            self.reward.config.quest_ignore_auto_complete_like_cpp,
                        )
                    }),
                    self.reward.world_test_consumer,
                );
            }
            if !quests_to_complete.is_empty() {
                drop(owner);
                let _ = self
                    .complete_represented_quests_after_objective_inline_like_cpp(
                        &store,
                        &mut quests_to_complete,
                    )
                    .await;
                owner = self.reward.player.quest_objective_access_like_cpp();
            }
        }

        drop(owner);
        for (quest_id, objective_id) in quests_to_complete {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };
            if self
                .complete_represented_quest_after_objective_like_cpp(&quest, objective_id)
                .await
            {
                let owner = self.reward.player.quest_objective_access_like_cpp();
                tracing::info!(
                    account = owner.account_id_like_cpp(),
                    quest_id,
                    "Quest objectives complete"
                );
            }
        }
        if any_objective_changed_completion_state {
            let _ = self.update_visible_gameobjects_or_spell_clicks_like_cpp();
            self.completion_state_refreshed = true;
        }
        let owner = self.reward.player.quest_objective_access_like_cpp();
        self.sync_player_registry_state_like_cpp(&owner);
    }
}
