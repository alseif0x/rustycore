//! Composition boundary for the C++ ObjectMgr quest catalog.

use anyhow::{Result, bail};
use wow_persistence::{QuestCatalogLoadOutcomeLikeCpp, QuestCatalogPersistencePortLikeCpp};

fn loaded_rows_like_cpp<T>(outcome: QuestCatalogLoadOutcomeLikeCpp<T>) -> Result<Vec<T>> {
    match outcome {
        QuestCatalogLoadOutcomeLikeCpp::Loaded(rows) => Ok(rows),
        QuestCatalogLoadOutcomeLikeCpp::Failed { reason } => bail!(reason),
    }
}

fn quest_objective_from_persistence_row_like_cpp(
    row: wow_persistence::QuestObjectivePersistenceRowLikeCpp,
) -> wow_data::quest::QuestObjective {
    wow_data::quest::QuestObjective {
        id: row.id,
        quest_id: row.quest_id,
        obj_type: row.obj_type,
        order: row.order,
        storage_index: row.storage_index,
        object_id: row.object_id,
        amount: row.amount,
        flags: row.flags,
        flags2: row.flags2,
        progress_bar_weight: row.progress_bar_weight,
        description: row.description,
        completion_effect: row.completion_effect.map(|effect| {
            wow_data::quest::QuestObjectiveAction {
                game_event_id: effect.game_event_id,
                spell_id: effect.spell_id,
                conversation_id: effect.conversation_id,
                update_phase_shift: effect.update_phase_shift,
                update_zone_auras: effect.update_zone_auras,
            }
        }),
    }
}

pub async fn load_quests_like_cpp(
    port: &dyn QuestCatalogPersistencePortLikeCpp,
) -> Result<wow_data::quest::QuestStore> {
    let template_rows = loaded_rows_like_cpp(port.load_quest_template_rows_like_cpp().await)?;
    let mut store = wow_data::quest::QuestStore::from_template_rows_like_cpp(
        template_rows
            .into_iter()
            .map(|r| wow_data::quest::QuestTemplate {
                id: r.id,
                quest_type: r.quest_type,
                quest_level: r.quest_level,
                quest_max_scaling_level: r.quest_max_scaling_level,
                quest_package_id: r.quest_package_id,
                min_level: r.min_level,
                quest_sort_id: r.quest_sort_id,
                quest_info_id: r.quest_info_id,
                suggested_group_num: r.suggested_group_num,
                reward_next_quest: r.reward_next_quest,
                reward_xp_difficulty: r.reward_xp_difficulty,
                reward_xp_multiplier: r.reward_xp_multiplier,
                reward_money_difficulty: r.reward_money_difficulty,
                reward_money_multiplier: r.reward_money_multiplier,
                reward_bonus_money: r.reward_bonus_money,
                reward_display_spell: r.reward_display_spell,
                reward_spell: r.reward_spell,
                reward_honor: r.reward_honor,
                reward_title_id: r.reward_title_id,
                reward_skill_line_id: r.reward_skill_line_id,
                reward_skill_points: r.reward_skill_points,
                reward_mail_template_id: r.reward_mail_template_id,
                reward_mail_delay_secs: r.reward_mail_delay_secs,
                reward_mail_sender_entry: r.reward_mail_sender_entry,
                reward_faction_ids: r.reward_faction_ids,
                reward_faction_values: r.reward_faction_values,
                reward_faction_overrides: r.reward_faction_overrides,
                reward_faction_cap_in: r.reward_faction_cap_in,
                reward_faction_flags: r.reward_faction_flags,
                source_item_id: r.source_item_id,
                source_item_count: r.source_item_count,
                source_spell_id: r.source_spell_id,
                limit_time_secs: r.limit_time_secs,
                expansion: r.expansion,
                flags: r.flags,
                flags_ex: r.flags_ex,
                flags_ex2: r.flags_ex2,
                special_flags: r.special_flags,
                event_id_for_quest: 0,
                reward_items: r.reward_items,
                reward_amounts: r.reward_amounts,
                reward_currencies: r.reward_currencies,
                reward_currency_amounts: r.reward_currency_amounts,
                item_drop: r.item_drop,
                item_drop_quantity: r.item_drop_quantity,
                log_title: r.log_title,
                log_description: r.log_description,
                quest_description: r.quest_description,
                area_description: r.area_description,
                quest_completion_log: r.quest_completion_log,
                objectives: Vec::new(),
                allowable_races: r.allowable_races,
                allowable_classes: r.allowable_classes,
                max_level: r.max_level,
                prev_quest_id: r.prev_quest_id,
                next_quest_id: r.next_quest_id,
                exclusive_group: r.exclusive_group,
                breadcrumb_for_quest_id: r.breadcrumb_for_quest_id,
                dependent_previous_quests: Vec::new(),
                dependent_breadcrumb_quests: Vec::new(),
                required_min_rep_faction: r.required_min_rep_faction,
                required_min_rep_value: r.required_min_rep_value,
                required_max_rep_faction: r.required_max_rep_faction,
                required_max_rep_value: r.required_max_rep_value,
                required_skill_id: r.required_skill_id,
                required_skill_points: r.required_skill_points,
                reward_choice_items: r.reward_choice_items,
                reward_choice_item_types: r.reward_choice_item_types,
            })
            .collect(),
    );

    store.apply_special_flag_rows_like_cpp(loaded_rows_like_cpp(
        port.load_quest_special_flag_rows_like_cpp().await,
    )?);
    store.apply_seasonal_relation_rows_like_cpp(loaded_rows_like_cpp(
        port.load_seasonal_quest_relation_rows_like_cpp().await,
    )?);
    store.apply_objective_rows_like_cpp(
        loaded_rows_like_cpp(port.load_quest_objective_rows_like_cpp().await)?
            .into_iter()
            .map(quest_objective_from_persistence_row_like_cpp)
            .collect(),
    );
    store.apply_creature_starter_rows_like_cpp(loaded_rows_like_cpp(
        port.load_creature_quest_starter_rows_like_cpp().await,
    )?);
    store.apply_creature_ender_rows_like_cpp(loaded_rows_like_cpp(
        port.load_creature_quest_ender_rows_like_cpp().await,
    )?);
    store.apply_gameobject_starter_rows_like_cpp(loaded_rows_like_cpp(
        port.load_gameobject_quest_starter_rows_like_cpp().await,
    )?);
    store.apply_gameobject_ender_rows_like_cpp(loaded_rows_like_cpp(
        port.load_gameobject_quest_ender_rows_like_cpp().await,
    )?);
    store.log_relation_counts_like_cpp();
    Ok(store)
}

/// Compose the live C++ `QuestPoolMgr` state (`QuestPools.cpp:65-256`):
/// loads `quest_pool_members`/`quest_pool_template` and `pool_quest_save`, prunes unknown
/// saved pool IDs (`CHAR_DEL_POOL_QUEST_SAVE`), clamps `numActive`, removes empty
/// `poolIndex` slots, and regenerates + persists missing/mismatched pools
/// (`CHAR_DEL_POOL_QUEST_SAVE` + `CHAR_INS_POOL_QUEST_SAVE`).
pub async fn load_quest_pool_store_like_cpp(
    quest_store: &wow_data::quest::QuestStore,
    world_port: &dyn QuestCatalogPersistencePortLikeCpp,
    char_port: &dyn wow_persistence::PeriodicQuestResetPersistencePortLikeCpp,
) -> Result<wow_data::quest::QuestPoolStoreLikeCpp> {
    let members = loaded_rows_like_cpp(world_port.load_quest_pool_member_rows_like_cpp().await)?;
    let saved = loaded_rows_like_cpp(char_port.load_pool_quest_save_rows_like_cpp().await)?;
    let (store, report) = wow_data::quest::QuestPoolStoreLikeCpp::from_rows_and_reconcile_like_cpp(
        quest_store,
        members
            .into_iter()
            .map(|row| wow_data::quest::QuestPoolMemberRowLikeCpp {
                quest_id: row.quest_id,
                pool_id: row.pool_id,
                pool_index: row.pool_index,
                num_active: row.num_active,
            }),
        saved
            .into_iter()
            .map(|row| wow_data::quest::QuestPoolSavedActiveRowLikeCpp {
                pool_id: row.pool_id,
                quest_id: row.quest_id,
            }),
    );
    if !report.unknown_saved_pool_ids.is_empty() {
        match char_port
            .delete_unknown_quest_pools_db_like_cpp(report.unknown_saved_pool_ids.clone())
            .await
        {
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed => {}
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason,
            }
            | wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                reason,
            } => {
                tracing::warn!(
                    error = %reason,
                    pools = ?report.unknown_saved_pool_ids,
                    "Startup cleanup of unknown pool_quest_save rows did not commit"
                );
            }
        }
    }
    if !report.regenerated_pools.is_empty() {
        match char_port
            .save_pool_quest_selections_db_like_cpp(report.regenerated_pools.clone())
            .await
        {
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed => {}
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason,
            }
            | wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                reason,
            } => {
                tracing::warn!(
                    error = %reason,
                    count = report.regenerated_pools.len(),
                    "Startup persistence of regenerated pool_quest_save rows did not commit"
                );
            }
        }
    }
    tracing::info!(
        daily = report.daily_pools,
        weekly = report.weekly_pools,
        monthly = report.monthly_pools,
        regenerated = report.regenerated_pools.len(),
        pruned_unknown = report.unknown_saved_pool_ids.len(),
        "Loaded C++ QuestPoolMgr state"
    );
    Ok(store)
}

/// Load [`wow_data::quest::QuestPoolStoreLikeCpp`], wrap in `Arc`, and register it as the
/// process-wide live quest-pool authority for periodic Daily/Weekly/Monthly rotation.
pub async fn load_quest_pool_store_arc_like_cpp(
    quest_store: &wow_data::quest::QuestStore,
    world_port: &dyn QuestCatalogPersistencePortLikeCpp,
    char_port: &dyn wow_persistence::PeriodicQuestResetPersistencePortLikeCpp,
) -> Result<std::sync::Arc<wow_data::quest::QuestPoolStoreLikeCpp>> {
    let store = std::sync::Arc::new(
        load_quest_pool_store_like_cpp(quest_store, world_port, char_port).await?,
    );
    wow_data::quest::install_global_quest_pool_store_like_cpp(std::sync::Arc::clone(&store));
    Ok(store)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use wow_persistence::{
        PersistenceFutureLikeCpp, QuestObjectivePersistenceRowLikeCpp,
        QuestTemplatePersistenceRowLikeCpp,
    };

    struct RecordingPort {
        calls: Mutex<Vec<&'static str>>,
        fail_at: Option<&'static str>,
    }

    impl RecordingPort {
        fn outcome<T>(&self, stage: &'static str) -> QuestCatalogLoadOutcomeLikeCpp<T> {
            self.calls.lock().unwrap().push(stage);
            if self.fail_at == Some(stage) {
                QuestCatalogLoadOutcomeLikeCpp::Failed {
                    reason: format!("{stage} read failed"),
                }
            } else {
                QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new())
            }
        }
    }

    impl QuestCatalogPersistencePortLikeCpp for RecordingPort {
        fn load_quest_template_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<QuestTemplatePersistenceRowLikeCpp>,
        > {
            Box::pin(async move { self.outcome("templates") })
        }

        fn load_quest_special_flag_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async move { self.outcome("special_flags") })
        }

        fn load_seasonal_quest_relation_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async move { self.outcome("seasonal_relations") })
        }

        fn load_quest_objective_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<QuestObjectivePersistenceRowLikeCpp>,
        > {
            Box::pin(async move { self.outcome("objectives") })
        }

        fn load_creature_quest_starter_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async move { self.outcome("creature_starters") })
        }

        fn load_creature_quest_ender_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async move { self.outcome("creature_enders") })
        }

        fn load_gameobject_quest_starter_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async move { self.outcome("gameobject_starters") })
        }

        fn load_gameobject_quest_ender_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async move { self.outcome("gameobject_enders") })
        }

        fn load_quest_pool_member_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<wow_persistence::QuestPoolMemberPersistenceRowLikeCpp>,
        > {
            Box::pin(async move { self.outcome("quest_pool_members") })
        }
    }

    struct PoolWorldPort {
        rows: Vec<wow_persistence::QuestPoolMemberPersistenceRowLikeCpp>,
        fail: bool,
    }

    impl QuestCatalogPersistencePortLikeCpp for PoolWorldPort {
        fn load_quest_template_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<QuestTemplatePersistenceRowLikeCpp>,
        > {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_quest_special_flag_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_seasonal_quest_relation_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_quest_objective_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<QuestObjectivePersistenceRowLikeCpp>,
        > {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_creature_quest_starter_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_creature_quest_ender_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_gameobject_quest_starter_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_gameobject_quest_ender_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
            Box::pin(async { QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }
        fn load_quest_pool_member_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<wow_persistence::QuestPoolMemberPersistenceRowLikeCpp>,
        > {
            let fail = self.fail;
            let rows = self.rows.clone();
            Box::pin(async move {
                if fail {
                    QuestCatalogLoadOutcomeLikeCpp::Failed {
                        reason: "world pool query failed".into(),
                    }
                } else {
                    QuestCatalogLoadOutcomeLikeCpp::Loaded(rows)
                }
            })
        }
    }

    struct PoolCharPort {
        rows: Vec<wow_persistence::QuestPoolSavedActivePersistenceRowLikeCpp>,
        fail: bool,
        deleted_unknown_pools: Mutex<Vec<Vec<u32>>>,
        saved_pool_selections: Mutex<Vec<Vec<(u32, Vec<u32>)>>>,
    }

    impl wow_persistence::PeriodicQuestResetPersistencePortLikeCpp for PoolCharPort {
        fn reset_daily_quests_db_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp,
        > {
            Box::pin(async {
                wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
        fn reset_weekly_quests_db_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp,
        > {
            Box::pin(async {
                wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
        fn reset_monthly_quests_db_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp,
        > {
            Box::pin(async {
                wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
        fn load_pool_quest_save_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            QuestCatalogLoadOutcomeLikeCpp<
                wow_persistence::QuestPoolSavedActivePersistenceRowLikeCpp,
            >,
        > {
            let fail = self.fail;
            let rows = self.rows.clone();
            Box::pin(async move {
                if fail {
                    QuestCatalogLoadOutcomeLikeCpp::Failed {
                        reason: "char pool_quest_save query failed".into(),
                    }
                } else {
                    QuestCatalogLoadOutcomeLikeCpp::Loaded(rows)
                }
            })
        }
        fn delete_unknown_quest_pools_db_like_cpp(
            &self,
            pool_ids: Vec<u32>,
        ) -> PersistenceFutureLikeCpp<
            '_,
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp,
        > {
            self.deleted_unknown_pools.lock().unwrap().push(pool_ids);
            Box::pin(async {
                wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
        fn save_pool_quest_selections_db_like_cpp(
            &self,
            pools: Vec<(u32, Vec<u32>)>,
        ) -> PersistenceFutureLikeCpp<
            '_,
            wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp,
        > {
            self.saved_pool_selections.lock().unwrap().push(pools);
            Box::pin(async {
                wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
    }

    #[tokio::test]
    async fn staged_port_preserves_the_eight_step_startup_order() {
        let port = RecordingPort {
            calls: Mutex::new(Vec::new()),
            fail_at: None,
        };
        load_quests_like_cpp(&port).await.unwrap();
        assert_eq!(
            *port.calls.lock().unwrap(),
            [
                "templates",
                "special_flags",
                "seasonal_relations",
                "objectives",
                "creature_starters",
                "creature_enders",
                "gameobject_starters",
                "gameobject_enders",
            ]
        );
    }

    #[tokio::test]
    async fn a_failed_stage_prevents_every_later_read() {
        let port = RecordingPort {
            calls: Mutex::new(Vec::new()),
            fail_at: Some("objectives"),
        };
        assert!(load_quests_like_cpp(&port).await.is_err());
        assert_eq!(
            *port.calls.lock().unwrap(),
            [
                "templates",
                "special_flags",
                "seasonal_relations",
                "objectives"
            ]
        );
    }

    #[test]
    fn objective_conversion_preserves_completion_action_and_absence_like_cpp() {
        let row = |completion_effect| wow_persistence::QuestObjectivePersistenceRowLikeCpp {
            id: 7,
            quest_id: 42,
            obj_type: 0,
            order: 0,
            storage_index: 0,
            object_id: 99,
            amount: 1,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            description: String::new(),
            completion_effect,
        };
        let effect = wow_persistence::QuestObjectiveActionPersistenceRowLikeCpp {
            game_event_id: Some(11),
            spell_id: Some(22),
            conversation_id: Some(33),
            update_phase_shift: true,
            update_zone_auras: true,
        };
        let objective = quest_objective_from_persistence_row_like_cpp(row(Some(effect.clone())));
        assert_eq!(
            objective.completion_effect,
            Some(wow_data::quest::QuestObjectiveAction {
                game_event_id: effect.game_event_id,
                spell_id: effect.spell_id,
                conversation_id: effect.conversation_id,
                update_phase_shift: effect.update_phase_shift,
                update_zone_auras: effect.update_zone_auras,
            })
        );
        assert!(
            quest_objective_from_persistence_row_like_cpp(row(None))
                .completion_effect
                .is_none()
        );
    }

    fn test_quest_template(id: u32, flags: u32) -> wow_data::quest::QuestTemplate {
        wow_data::quest::QuestTemplate {
            id,
            quest_type: 2,
            quest_level: 80,
            quest_max_scaling_level: 80,
            quest_package_id: 0,
            min_level: 1,
            quest_sort_id: 12,
            quest_info_id: 0,
            suggested_group_num: 0,
            reward_next_quest: 0,
            reward_xp_difficulty: 0,
            reward_xp_multiplier: 1.0,
            reward_money_difficulty: 0,
            reward_money_multiplier: 1.0,
            reward_bonus_money: 0,
            reward_display_spell: [0; wow_data::quest::QUEST_REWARD_DISPLAY_SPELL_COUNT],
            reward_spell: 0,
            reward_honor: 0,
            reward_title_id: 0,
            reward_skill_line_id: 0,
            reward_skill_points: 0,
            reward_mail_template_id: 0,
            reward_mail_delay_secs: 0,
            reward_mail_sender_entry: 0,
            reward_faction_ids: [0; wow_data::quest::QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_values: [0; wow_data::quest::QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_overrides: [0; wow_data::quest::QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_cap_in: [0; wow_data::quest::QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_flags: 0,
            source_item_id: 0,
            source_item_count: 0,
            source_spell_id: 0,
            limit_time_secs: 0,
            expansion: 2,
            flags,
            flags_ex: 0,
            flags_ex2: 0,
            special_flags: 0,
            event_id_for_quest: 0,
            reward_items: [0; wow_data::quest::QUEST_REWARD_ITEM_COUNT],
            reward_amounts: [0; wow_data::quest::QUEST_REWARD_ITEM_COUNT],
            reward_currencies: [0; wow_data::quest::QUEST_REWARD_CURRENCY_COUNT],
            reward_currency_amounts: [0; wow_data::quest::QUEST_REWARD_CURRENCY_COUNT],
            item_drop: [0; wow_data::quest::QUEST_ITEM_DROP_COUNT],
            item_drop_quantity: [0; wow_data::quest::QUEST_ITEM_DROP_COUNT],
            log_title: format!("Quest {id}"),
            log_description: String::new(),
            quest_description: String::new(),
            area_description: String::new(),
            quest_completion_log: String::new(),
            objectives: Vec::new(),
            allowable_races: 0,
            allowable_classes: 0,
            max_level: 80,
            prev_quest_id: 0,
            next_quest_id: 0,
            exclusive_group: 0,
            breadcrumb_for_quest_id: 0,
            dependent_previous_quests: Vec::new(),
            dependent_breadcrumb_quests: Vec::new(),
            required_min_rep_faction: 0,
            required_min_rep_value: 0,
            required_max_rep_faction: 0,
            required_max_rep_value: 0,
            required_skill_id: 0,
            required_skill_points: 0,
            reward_choice_items: [(0, 0); wow_data::quest::QUEST_REWARD_CHOICES_COUNT],
            reward_choice_item_types: [0; wow_data::quest::QUEST_REWARD_CHOICES_COUNT],
        }
    }

    #[tokio::test]
    async fn quest_pool_store_loader_composes_world_members_and_saved_active_rows() {
        let quest_store = wow_data::quest::QuestStore::from_template_rows_like_cpp(vec![
            test_quest_template(9001, wow_data::quest::QUEST_FLAGS_DAILY_LIKE_CPP),
            test_quest_template(9002, wow_data::quest::QUEST_FLAGS_DAILY_LIKE_CPP),
            test_quest_template(9003, 0),
        ]);

        let world_port = PoolWorldPort {
            rows: vec![
                wow_persistence::QuestPoolMemberPersistenceRowLikeCpp {
                    quest_id: 9001,
                    pool_id: 77,
                    pool_index: 0,
                    num_active: Some(1),
                },
                wow_persistence::QuestPoolMemberPersistenceRowLikeCpp {
                    quest_id: 9002,
                    pool_id: 77,
                    pool_index: 1,
                    num_active: Some(1),
                },
            ],
            fail: false,
        };
        let char_port = PoolCharPort {
            rows: vec![wow_persistence::QuestPoolSavedActivePersistenceRowLikeCpp {
                pool_id: 77,
                quest_id: 9001,
            }],
            fail: false,
            deleted_unknown_pools: Mutex::new(Vec::new()),
            saved_pool_selections: Mutex::new(Vec::new()),
        };
        let pool_store = load_quest_pool_store_like_cpp(&quest_store, &world_port, &char_port)
            .await
            .unwrap();
        assert!(pool_store.is_quest_active_like_cpp(9001));
        assert!(!pool_store.is_quest_active_like_cpp(9002));
        assert!(pool_store.is_quest_active_like_cpp(9003));
        assert!(char_port.deleted_unknown_pools.lock().unwrap().is_empty());
        assert!(char_port.saved_pool_selections.lock().unwrap().is_empty());

        // Fresh empty `pool_quest_save` + unknown pool 404 regenerates pool 77 and prunes 404.
        let fresh_char = PoolCharPort {
            rows: vec![wow_persistence::QuestPoolSavedActivePersistenceRowLikeCpp {
                pool_id: 404,
                quest_id: 9999,
            }],
            fail: false,
            deleted_unknown_pools: Mutex::new(Vec::new()),
            saved_pool_selections: Mutex::new(Vec::new()),
        };
        let regenerated = load_quest_pool_store_like_cpp(&quest_store, &world_port, &fresh_char)
            .await
            .unwrap();
        let active_count = [9001_u32, 9002_u32]
            .into_iter()
            .filter(|&qid| regenerated.is_quest_active_like_cpp(qid))
            .count();
        assert_eq!(active_count, 1);
        assert_eq!(
            *fresh_char.deleted_unknown_pools.lock().unwrap(),
            vec![vec![404]]
        );
        let saved = fresh_char.saved_pool_selections.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].len(), 1);
        assert_eq!(saved[0][0].0, 77);
        assert_eq!(saved[0][0].1.len(), 1);

        // Failure in either world or char port propagates as Err.
        let bad_world = PoolWorldPort {
            rows: Vec::new(),
            fail: true,
        };
        assert!(
            load_quest_pool_store_like_cpp(&quest_store, &bad_world, &char_port)
                .await
                .is_err()
        );
        let bad_char = PoolCharPort {
            rows: Vec::new(),
            fail: true,
            deleted_unknown_pools: Mutex::new(Vec::new()),
            saved_pool_selections: Mutex::new(Vec::new()),
        };
        assert!(
            load_quest_pool_store_like_cpp(&quest_store, &world_port, &bad_char)
                .await
                .is_err()
        );
    }
}
