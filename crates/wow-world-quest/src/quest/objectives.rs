// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Ordered quest-objective event draining and its selected application owner.

use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_world_core::session::QuestObjectiveAccessLikeCpp;
use wow_world_loot::LootState;

mod area_trigger;
mod completion_refresh;
mod context;
mod currency_and_reputation;
#[cfg(any(test, feature = "test-fixtures"))]
pub use self::context::QuestObjectiveRegistryFixtureRefsLikeCpp;
pub use self::context::{
    QuestObjectiveCompletionSpellLikeCpp, QuestObjectiveProgressCx,
    trigger_objective_completion_conversation_like_cpp,
};

use super::{
    QuestRewardCx, RepresentedQuestObjectiveProgressEventLikeCpp,
    objective_progress::{
        current_quest_gameplay_snapshot_like_cpp,
        invalidate_player_quest_status_authority_like_cpp,
        mark_quest_incomplete_if_complete_like_cpp, update_objective_count_like_cpp,
    },
};

impl<'cx, 'session> QuestObjectiveProgressCx<'cx, 'session> {
    pub fn new(
        reward: &'cx mut QuestRewardCx<'session>,
        loot: &'cx LootState,
        world_entities: &'cx wow_world_entities::WorldEntitiesState,
        item_guid_generator: &'cx ObjectGuidGenerator,
        #[cfg(any(test, feature = "test-fixtures"))]
        reputation_fixture: &'cx mut super::QuestRewardReputationFixtureRefsLikeCpp<
            'session,
        >,
        #[cfg(any(test, feature = "test-fixtures"))]
        xp_fixtures: &'cx mut super::QuestXpGainFixtureRefsLikeCpp<'session>,
        #[cfg(any(test, feature = "test-fixtures"))]
        teleport_fixture: &'cx mut wow_world_core::session::state::TeleportState,
        #[cfg(any(test, feature = "test-fixtures"))]
        item_planning_fixtures: &'cx super::QuestRewardItemPlanningFixtureRefsLikeCpp<
            'session,
        >,
        #[cfg(any(test, feature = "test-fixtures"))] player_game_master_fixture: &'cx bool,
        #[cfg(any(test, feature = "test-fixtures"))]
        registry_fixtures: QuestObjectiveRegistryFixtureRefsLikeCpp<'cx>,
    ) -> Self {
        Self {
            reward,
            loot,
            world_entities,
            item_guid_generator,
            #[cfg(any(test, feature = "test-fixtures"))]
            reputation_fixture,
            #[cfg(any(test, feature = "test-fixtures"))]
            xp_fixtures,
            #[cfg(any(test, feature = "test-fixtures"))]
            teleport_fixture,
            #[cfg(any(test, feature = "test-fixtures"))]
            item_planning_fixtures,
            #[cfg(any(test, feature = "test-fixtures"))]
            player_game_master_fixture,
            #[cfg(any(test, feature = "test-fixtures"))]
            registry_fixtures,
            deferred_completion_spell: None,
            completion_state_refreshed: false,
            update_zone_auras: false,
            update_phase_shift: false,
        }
    }

    pub fn take_deferred_completion_spell_like_cpp(
        &mut self,
    ) -> Option<context::QuestObjectiveCompletionSpellLikeCpp> {
        self.deferred_completion_spell.take()
    }

    pub fn take_completion_state_refreshed_like_cpp(&mut self) -> bool {
        std::mem::take(&mut self.completion_state_refreshed)
    }

    pub fn take_update_zone_auras_like_cpp(&mut self) -> bool {
        std::mem::take(&mut self.update_zone_auras)
    }

    pub fn take_update_phase_shift_like_cpp(&mut self) -> bool {
        std::mem::take(&mut self.update_phase_shift)
    }

    fn sync_player_registry_state_like_cpp(&self, owner: &QuestObjectiveAccessLikeCpp<'_>) {
        #[cfg(any(test, feature = "test-fixtures"))]
        let (health, max_health, alive) = self.xp_fixtures.vitals_fixture_refs_like_cpp();
        super::completion::sync_quest_completion_registry_like_cpp(
            owner,
            self.loot,
            #[cfg(any(test, feature = "test-fixtures"))]
            self.registry_fixtures.spell_state,
            #[cfg(any(test, feature = "test-fixtures"))]
            self.reward.quest_state,
            #[cfg(any(test, feature = "test-fixtures"))]
            (
                self.registry_fixtures.mount_vehicle,
                self.registry_fixtures.vehicle_seat_flags,
                self.registry_fixtures.vehicle_seat_id,
                self.registry_fixtures.pet_guid,
            ),
            #[cfg(any(test, feature = "test-fixtures"))]
            self.registry_fixtures.position,
            #[cfg(any(test, feature = "test-fixtures"))]
            health,
            #[cfg(any(test, feature = "test-fixtures"))]
            max_health,
            #[cfg(any(test, feature = "test-fixtures"))]
            alive,
            #[cfg(any(test, feature = "test-fixtures"))]
            &*self.reward.player_level,
            #[cfg(any(test, feature = "test-fixtures"))]
            self.registry_fixtures.transport,
            #[cfg(any(test, feature = "test-fixtures"))]
            self.reward.world_test_consumer,
        );
    }

    /// C++ `Player::CompleteQuest` for a quest whose objectives are now met.
    pub async fn complete_represented_quest_after_add_like_cpp(
        &mut self,
        quest: &wow_data::quest::QuestTemplate,
    ) -> bool {
        self.complete_represented_quest_after_objective_like_cpp(quest, 0)
            .await
    }

    /// C++ objective-completion path, including the tracking-event auto-reward.
    pub async fn complete_represented_quest_after_objective_like_cpp(
        &mut self,
        quest: &wow_data::quest::QuestTemplate,
        ignored_objective_id: u32,
    ) -> bool {
        let can_complete = {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            current_quest_gameplay_snapshot_like_cpp(
                &owner,
                self.reward.quest_state,
                self.reward.world_test_consumer,
            )
            .and_then(|state| {
                let status = state.statuses_like_cpp().get(&quest.id)?;
                let quest_already_rewarded =
                    state.rewarded_quest_ids_like_cpp().contains(&quest.id);
                Some(
                    wow_entities::represented_can_complete_quest_after_objective_like_cpp(
                        status,
                        &quest.objective_rules_like_cpp(),
                        ignored_objective_id,
                        quest_already_rewarded,
                    ),
                )
            })
            .unwrap_or(false)
        };
        if !can_complete {
            return false;
        }

        let tracking_event =
            (quest.flags & wow_constants::quest::QUEST_FLAGS_TRACKING_EVENT_LIKE_CPP) != 0;
        let completed = {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            super::completion::complete_represented_quest_status_like_cpp(
                &owner,
                self.reward.quest_state,
                quest.id,
                tracking_event,
                super::objective_progress::should_mark_quest_status_default_like_cpp(
                    quest,
                    self.reward.config.quest_ignore_auto_complete_like_cpp,
                ),
                self.reward.world_test_consumer,
            )
        };
        if !completed {
            return false;
        }
        self.reward
            .quest_state
            .push_pending_completed_quest_update_id_like_cpp(quest.id);
        // C++ `SetQuestStatus` → `SendQuestUpdate` ends with
        // `UpdateVisibleGameobjectsOrSpellClicks` (`Player.cpp:15557`, `:15672`),
        // before `CompleteQuest` runs the tracking-event reward (`:14496`).
        let _ = self.update_visible_gameobjects_or_spell_clicks_like_cpp();
        {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            self.sync_player_registry_state_like_cpp(&owner);
        }

        if tracking_event {
            let quest_giver_guid = self
                .reward
                .player
                .player_guid_like_cpp()
                .unwrap_or(ObjectGuid::new(0, 0));
            let rewarded = self
                .reward
                .reward_quest_with_generator_like_cpp(
                    self.item_guid_generator,
                    quest,
                    quest_giver_guid,
                    0,
                    wow_constants::quest::QUEST_CHOICE_LOOT_ITEM_TYPE_ITEM_LIKE_CPP,
                    wow_constants::quest::QUEST_CHOICE_LOOT_ITEM_TYPE_ITEM_LIKE_CPP,
                    wow_constants::quest::QUEST_CHOICE_LOOT_ITEM_TYPE_CURRENCY_LIKE_CPP,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    &mut *self.xp_fixtures,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    &mut *self.teleport_fixture,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    self.item_planning_fixtures,
                    self.loot,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    self.registry_fixtures.transport,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    (
                        self.registry_fixtures.mount_vehicle,
                        self.registry_fixtures.vehicle_seat_flags,
                        self.registry_fixtures.vehicle_seat_id,
                        self.registry_fixtures.pet_guid,
                    ),
                    #[cfg(any(test, feature = "test-fixtures"))]
                    &mut *self.reputation_fixture,
                )
                .await;
            if rewarded {
                self.reward
                    .quest_state
                    .push_pending_auto_rewarded_quest_like_cpp(quest.clone(), quest_giver_guid);
                self.reward
                    .quest_state
                    .mark_latest_tracking_event_auto_reward_like_cpp(quest.id);
                Box::pin(self.drain_represented_quest_objective_progress_like_cpp()).await;
            }
        }
        if self.reward.config.quest_enable_quest_tracker_like_cpp {
            let owner = self.reward.player.quest_objective_access_like_cpp();
            super::objective_progress::persist_quest_tracker_completion_like_cpp(
                &owner,
                self.reward.lifecycle,
                quest.id,
            )
            .await;
        }
        true
    }

    async fn complete_represented_quests_after_add_inline_like_cpp(
        &mut self,
        store: &wow_data::quest::QuestStore,
        quest_ids: &mut Vec<u32>,
    ) -> Vec<u32> {
        let mut completed_quest_ids = Vec::new();
        for quest_id in std::mem::take(quest_ids) {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };
            if self
                .complete_represented_quest_after_add_like_cpp(&quest)
                .await
            {
                completed_quest_ids.push(quest_id);
                let owner = self.reward.player.quest_objective_access_like_cpp();
                tracing::info!(
                    account = owner.account_id_like_cpp(),
                    quest_id,
                    "Quest objectives complete"
                );
            }
        }
        completed_quest_ids
    }

    async fn complete_represented_quests_after_objective_inline_like_cpp(
        &mut self,
        store: &wow_data::quest::QuestStore,
        objectives: &mut Vec<(u32, u32)>,
    ) -> Vec<u32> {
        let mut completed_quest_ids = Vec::new();
        for (quest_id, objective_id) in std::mem::take(objectives) {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };
            if self
                .complete_represented_quest_after_objective_like_cpp(&quest, objective_id)
                .await
            {
                completed_quest_ids.push(quest_id);
                let owner = self.reward.player.quest_objective_access_like_cpp();
                tracing::info!(
                    account = owner.account_id_like_cpp(),
                    quest_id,
                    "Quest objectives complete"
                );
            }
        }
        completed_quest_ids
    }

    pub async fn drain_represented_quest_objective_progress_like_cpp(&mut self) {
        if !self
            .reward
            .quest_state
            .begin_represented_quest_objective_progress_drain_like_cpp()
        {
            return;
        }

        while let Some(event) = self
            .reward
            .quest_state
            .pop_represented_quest_objective_progress_like_cpp()
        {
            match event {
                RepresentedQuestObjectiveProgressEventLikeCpp::RewardMoneyChanged {
                    old_money,
                    new_money,
                } => {
                    self.update_money_quest_objective_progress_like_cpp(old_money, new_money)
                        .await;
                }
                RepresentedQuestObjectiveProgressEventLikeCpp::MoneyChanged {
                    old_money,
                    new_money,
                } => {
                    // AzerothCore `OnPlayerMoneyChanged` (`Player.cpp:11688`),
                    // observed at the one post-commit point every money path
                    // feeds: each queued change is drained exactly once (#1444).
                    if self
                        .reward
                        .module_hooks
                        .money_changed_hook_wanted_like_cpp()
                        && let Some(guid) = self.reward.player.player_guid_like_cpp()
                    {
                        self.reward.module_hooks.player_money_changed_like_cpp(
                            self.reward.player.packet_publication_access_like_cpp(),
                            &crate::PlayerMoneyChangedHookEventLikeCpp {
                                guid,
                                old_money,
                                new_money,
                            },
                        );
                    }
                    self.update_money_quest_objective_progress_like_cpp(old_money, new_money)
                        .await;
                }
                RepresentedQuestObjectiveProgressEventLikeCpp::CurrencyChanged {
                    currency_id,
                    change,
                } => {
                    let object_id = i32::try_from(currency_id).unwrap_or(i32::MAX);
                    self.update_currency_quest_objective_progress_like_cpp(currency_id, change)
                        .await;
                    self.update_storing_value_quest_objective_progress_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_HAVE_CURRENCY_LIKE_CPP,
                        object_id,
                        change,
                        ObjectGuid::new(0, 0),
                    )
                    .await;
                    self.update_storing_value_quest_objective_progress_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_OBTAIN_CURRENCY_LIKE_CPP,
                        object_id,
                        change,
                        ObjectGuid::new(0, 0),
                    )
                    .await;
                }
                RepresentedQuestObjectiveProgressEventLikeCpp::ReputationChanged {
                    faction_id,
                    change,
                } => {
                    let object_id = i32::try_from(faction_id).unwrap_or(i32::MAX);
                    self.update_reputation_quest_objective_progress_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_MIN_REPUTATION_LIKE_CPP,
                        faction_id,
                        change,
                    )
                    .await;
                    self.update_reputation_quest_objective_progress_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_MAX_REPUTATION_LIKE_CPP,
                        faction_id,
                        change,
                    )
                    .await;
                    self.update_storing_value_quest_objective_progress_like_cpp(
                        wow_constants::quest::QUEST_OBJECTIVE_INCREASE_REPUTATION_LIKE_CPP,
                        object_id,
                        change,
                        ObjectGuid::new(0, 0),
                    )
                    .await;
                }
            }
        }

        self.reward
            .quest_state
            .finish_represented_quest_objective_progress_drain_like_cpp();
    }

    pub async fn update_storing_value_quest_objective_progress_like_cpp(
        &mut self,
        objective_type: u8,
        object_id: i32,
        add_count: i32,
        credit_guid: ObjectGuid,
    ) {
        let mut owner = self.reward.player.quest_objective_access_like_cpp();
        invalidate_player_quest_status_authority_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        );

        use wow_packet::packets::quest::{QuestUpdateAddCredit, QuestUpdateAddPvpCredit};

        let Some(store) = self.reward.catalogs.quests.store.clone() else {
            return;
        };

        let victim_team = if objective_type
            == wow_constants::quest::QUEST_OBJECTIVE_PLAYERKILLS_LIKE_CPP
            && !credit_guid.is_empty()
        {
            owner.quest_credit_effective_team_like_cpp(credit_guid)
        } else {
            None
        };
        let player_team = owner.player_effective_team_like_cpp().unwrap_or_else(|| {
            wow_world_core::session::player_team_for_race_cpp(
                self.reward.player.player_race_like_cpp(),
            )
        });
        let Some(quests) = current_quest_gameplay_snapshot_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        ) else {
            return;
        };
        let map_difficulty = owner.current_map_difficulty_id_like_cpp();
        let in_raid_group = owner.current_player_is_in_raid_group_like_cpp();
        let matching: Vec<(u32, usize, i32, u32, u32)> = quests
            .statuses_like_cpp()
            .values()
            .filter(|qs| {
                matches!(
                    qs.status,
                    wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP
                        | wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP
                )
            })
            .flat_map(|qs| {
                let quest = store.get(qs.quest_id)?;
                if in_raid_group
                    && !quest.allows_objective_progress_in_raid_like_cpp(
                        objective_type,
                        map_difficulty,
                        self.reward.config.quest_ignore_raid_like_cpp,
                    )
                {
                    return None;
                }
                Some(quest.objectives.iter().enumerate().filter_map(move |(objective_index, obj)| {
                    if obj.obj_type != objective_type || obj.object_id != object_id {
                        return None;
                    }
                    if (quest.flags_ex
                        & wow_constants::quest::QUEST_FLAGS_EX_NO_CREDIT_FOR_PROXY_LIKE_CPP)
                        != 0
                        && objective_type == wow_constants::quest::QUEST_OBJECTIVE_MONSTER_LIKE_CPP
                        && credit_guid.is_empty()
                    {
                        return None;
                    }
                    if objective_type
                        == wow_constants::quest::QUEST_OBJECTIVE_PLAYERKILLS_LIKE_CPP
                        && (obj.flags
                            & wow_constants::quest::QUEST_OBJECTIVE_FLAG_KILL_PLAYERS_SAME_FACTION_LIKE_CPP)
                            != 0
                        && victim_team.is_some_and(|team| team != player_team)
                    {
                        return None;
                    }
                    let Ok(idx) = usize::try_from(obj.storage_index) else {
                        return None;
                    };
                    if !wow_entities::represented_quest_objective_completable_like_cpp(
                        qs,
                        &quest.objective_rules_like_cpp(),
                        objective_index,
                    ) {
                        return None;
                    }
                    Some((qs.quest_id, idx, obj.amount, obj.id, obj.flags))
                }))
            })
            .flatten()
            .collect();

        let mut quests_to_complete = Vec::new();
        let mut any_objective_changed_completion_state = false;
        for (quest_id, obj_idx, required, objective_id, objective_flags) in matching {
            let Some(current) = update_objective_count_like_cpp(
                &owner,
                self.reward.quest_state,
                quest_id,
                obj_idx,
                required,
                add_count,
                self.reward.world_test_consumer,
            ) else {
                continue;
            };

            tracing::debug!(
                account = owner.account_id_like_cpp(),
                quest_id,
                obj_idx,
                current,
                required,
                objective_type,
                object_id,
                "Quest objective progress"
            );

            let objective_was_complete = current.saturating_sub(add_count) >= required;
            let objective_is_now_complete = current >= required;
            if objective_was_complete != objective_is_now_complete {
                any_objective_changed_completion_state = true;
            }
            if !objective_is_now_complete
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
                        super::objective_progress::should_mark_quest_status_default_like_cpp(
                            quest,
                            self.reward.config.quest_ignore_auto_complete_like_cpp,
                        )
                    }),
                    self.reward.world_test_consumer,
                );
            }

            if add_count > 0
                && (objective_flags
                    & wow_constants::quest::QUEST_OBJECTIVE_FLAG_HIDE_CREDIT_MSG_LIKE_CPP)
                    == 0
            {
                if objective_type == wow_constants::quest::QUEST_OBJECTIVE_PLAYERKILLS_LIKE_CPP {
                    let _ = self.reward.send_packet_like_cpp(&QuestUpdateAddPvpCredit {
                        quest_id,
                        count: current as u16,
                    });
                } else {
                    let _ = self.reward.send_packet_like_cpp(&QuestUpdateAddCredit {
                        victim_guid: credit_guid,
                        quest_id,
                        object_id,
                        count: current as u16,
                        required: required as u16,
                        objective_type,
                    });
                }
            }

            if current >= required {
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
                            .complete_represented_quests_after_add_inline_like_cpp(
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
                    let quest_already_rewarded =
                        quests.rewarded_quest_ids_like_cpp().contains(&quest_id);
                    if quests
                        .statuses_like_cpp()
                        .get(&quest_id)
                        .is_some_and(|status| {
                            wow_entities::represented_can_complete_quest_after_objective_like_cpp(
                                status,
                                &quest.objective_rules_like_cpp(),
                                objective_id,
                                quest_already_rewarded,
                            )
                        })
                    {
                        quests_to_complete.push(quest_id);
                    }
                }
            }
            if !quests_to_complete.is_empty() {
                drop(owner);
                let _ = self
                    .complete_represented_quests_after_add_inline_like_cpp(
                        &store,
                        &mut quests_to_complete,
                    )
                    .await;
                owner = self.reward.player.quest_objective_access_like_cpp();
            }
        }

        drop(owner);
        for quest_id in quests_to_complete {
            let Some(quest) = store.get(quest_id).cloned() else {
                continue;
            };
            let completed = self
                .complete_represented_quest_after_add_like_cpp(&quest)
                .await;
            if completed {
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

    pub async fn update_storing_flag_quest_objective_progress_like_cpp(
        &mut self,
        objective_type: u8,
        object_id: i32,
        add_count: i32,
    ) {
        let mut owner = self.reward.player.quest_objective_access_like_cpp();
        invalidate_player_quest_status_authority_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        );
        use wow_packet::packets::quest::QuestUpdateAddCreditSimple;

        let Some(store) = self.reward.catalogs.quests.store.clone() else {
            return;
        };
        let Some(quests) = current_quest_gameplay_snapshot_like_cpp(
            &owner,
            self.reward.quest_state,
            self.reward.world_test_consumer,
        ) else {
            return;
        };
        let map_difficulty = owner.current_map_difficulty_id_like_cpp();
        let in_raid_group = owner.current_player_is_in_raid_group_like_cpp();
        let matching: Vec<(u32, usize, u32, u32, bool)> = quests
            .statuses_like_cpp()
            .values()
            .filter(|qs| {
                matches!(
                    qs.status,
                    wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP
                        | wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP
                )
            })
            .flat_map(|qs| {
                let quest = store.get(qs.quest_id)?;
                if in_raid_group
                    && !quest.allows_objective_progress_in_raid_like_cpp(
                        objective_type,
                        map_difficulty,
                        self.reward.config.quest_ignore_raid_like_cpp,
                    )
                {
                    return None;
                }
                Some(quest.objectives.iter().enumerate().filter_map(
                    move |(objective_index, obj)| {
                        if obj.obj_type != objective_type
                            || obj.object_id != object_id
                            || !obj.is_storing_flag_like_cpp()
                        {
                            return None;
                        }
                        let Ok(idx) = usize::try_from(obj.storage_index) else {
                            return None;
                        };
                        if !wow_entities::represented_quest_objective_completable_like_cpp(
                            qs,
                            &quest.objective_rules_like_cpp(),
                            objective_index,
                        ) {
                            return None;
                        }
                        let objective_was_complete = qs
                            .objective_counts
                            .get(idx)
                            .is_some_and(|count| *count != 0);
                        Some((qs.quest_id, idx, obj.id, obj.flags, objective_was_complete))
                    },
                ))
            })
            .flatten()
            .collect();

        let mut quests_to_complete = Vec::new();
        let mut any_objective_changed_completion_state = false;
        for (quest_id, obj_idx, objective_id, objective_flags, objective_was_complete) in matching {
            if objective_was_complete && add_count >= 0 {
                continue;
            }
            let Some((objective_was_complete, objective_is_now_complete)) =
                super::objective_progress::update_storing_flag_like_cpp(
                    &owner,
                    self.reward.quest_state,
                    quest_id,
                    obj_idx,
                    add_count,
                    self.reward.world_test_consumer,
                )
            else {
                continue;
            };
            if objective_was_complete != objective_is_now_complete {
                any_objective_changed_completion_state = true;
            }
            if add_count > 0
                && (objective_flags
                    & wow_constants::quest::QUEST_OBJECTIVE_FLAG_HIDE_CREDIT_MSG_LIKE_CPP)
                    == 0
            {
                let _ = self
                    .reward
                    .send_packet_like_cpp(&QuestUpdateAddCreditSimple {
                        quest_id,
                        object_id,
                        objective_type,
                    });
            }
            if !objective_was_complete && objective_is_now_complete {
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
            } else if (objective_flags
                & wow_constants::quest::QUEST_OBJECTIVE_FLAG_OPTIONAL_LIKE_CPP)
                == 0
            {
                mark_quest_incomplete_if_complete_like_cpp(
                    &owner,
                    self.reward.quest_state,
                    quest_id,
                    wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                    wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                    store.get(quest_id).is_some_and(|quest| {
                        super::objective_progress::should_mark_quest_status_default_like_cpp(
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
