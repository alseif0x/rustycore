//! MariaDB adapter for the C++ ObjectMgr quest startup catalog.

use crate::field_like_cpp::{FieldNumberLikeCpp, FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{WorldDatabase, WorldStatements};
use anyhow::Result;
use std::sync::Arc;
use wow_persistence::*;

fn indexed_fields_like_cpp<T: FieldNumberLikeCpp, const N: usize>(
    row: &[NativeFieldLikeCpp],
    columns: [usize; N],
    field_prefix: &str,
) -> Result<[T; N]> {
    let mut values = [T::default(); N];
    for (index, (column, target)) in columns.into_iter().zip(values.iter_mut()).enumerate() {
        *target = row.get_like_cpp(column, &format!("{field_prefix}{}", index + 1))?;
    }
    Ok(values)
}

fn map_quest_template_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<QuestTemplatePersistenceRowLikeCpp> {
    let mut reward_choice_items = [(0u32, 0u32); 6];
    for (index, (id_col, count_col)) in [(52, 53), (54, 55), (56, 57), (58, 59), (60, 61), (62, 63)]
        .into_iter()
        .enumerate()
    {
        reward_choice_items[index] = (
            row.get_like_cpp(
                id_col,
                &format!("quest_template.RewardChoiceItemID{}", index + 1),
            )?,
            row.get_like_cpp(
                count_col,
                &format!("quest_template.RewardChoiceItemQuantity{}", index + 1),
            )?,
        );
    }
    Ok(QuestTemplatePersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "quest_template.ID")?,
        quest_type: row.get_like_cpp(1, "quest_template.QuestType")?,
        quest_level: row.get_like_cpp(2, "quest_template.QuestLevel")?,
        quest_max_scaling_level: row.get_like_cpp(3, "quest_template.QuestMaxScalingLevel")?,
        quest_package_id: row.get_like_cpp(4, "quest_template.QuestPackageID")?,
        min_level: row.get_like_cpp(5, "quest_template.MinLevel")?,
        quest_sort_id: row.get_like_cpp(6, "quest_template.QuestSortID")?,
        quest_info_id: row.get_like_cpp(7, "quest_template.QuestInfoID")?,
        suggested_group_num: row.get_like_cpp(8, "quest_template.SuggestedGroupNum")?,
        reward_next_quest: row.get_like_cpp(9, "quest_template.RewardNextQuest")?,
        reward_xp_difficulty: row.get_like_cpp(10, "quest_template.RewardXPDifficulty")?,
        reward_xp_multiplier: row.get_like_cpp(11, "quest_template.RewardXPMultiplier")?,
        reward_money_difficulty: row.get_like_cpp(12, "quest_template.RewardMoneyDifficulty")?,
        reward_money_multiplier: row.get_like_cpp(13, "quest_template.RewardMoneyMultiplier")?,
        reward_bonus_money: row.get_like_cpp(14, "quest_template.RewardBonusMoney")?,
        reward_display_spell: indexed_fields_like_cpp(
            row,
            [15, 16, 17],
            "quest_template.RewardDisplaySpell",
        )?,
        reward_spell: row.get_like_cpp(18, "quest_template.RewardSpell")?,
        reward_honor: row.get_like_cpp(19, "quest_template.RewardHonor")?,
        reward_title_id: row.get_like_cpp(89, "quest_template.RewardTitle")?,
        reward_skill_line_id: row.get_like_cpp(87, "quest_template.RewardSkillLineID")?,
        reward_skill_points: row.get_like_cpp(88, "quest_template.RewardNumSkillUps")?,
        reward_mail_template_id: row
            .get_like_cpp(90, "quest_template_addon.RewardMailTemplateID")?,
        reward_mail_delay_secs: row.get_like_cpp(91, "quest_template_addon.RewardMailDelay")?,
        reward_mail_sender_entry: row
            .get_like_cpp(92, "quest_mail_sender.RewardMailSenderEntry")?,
        reward_faction_ids: indexed_fields_like_cpp(
            row,
            [93, 97, 101, 105, 109],
            "quest_template.RewardFactionID",
        )?,
        reward_faction_values: indexed_fields_like_cpp(
            row,
            [94, 98, 102, 106, 110],
            "quest_template.RewardFactionValue",
        )?,
        reward_faction_overrides: indexed_fields_like_cpp(
            row,
            [95, 99, 103, 107, 111],
            "quest_template.RewardFactionOverride",
        )?,
        reward_faction_cap_in: indexed_fields_like_cpp(
            row,
            [96, 100, 104, 108, 112],
            "quest_template.RewardFactionCapIn",
        )?,
        reward_faction_flags: row.get_like_cpp(113, "quest_template.RewardFactionFlags")?,
        source_item_id: row.get_like_cpp(69, "quest_template.StartItem")?,
        source_item_count: row.get_like_cpp(71, "quest_template_addon.ProvidedItemCount")?,
        source_spell_id: row.get_like_cpp(70, "quest_template_addon.SourceSpellID")?,
        limit_time_secs: row.get_like_cpp(72, "quest_template.TimeAllowed")?,
        expansion: row.get_like_cpp(68, "quest_template.Expansion")?,
        flags: row.get_like_cpp(20, "quest_template.Flags")?,
        flags_ex: row.get_like_cpp(21, "quest_template.FlagsEx")?,
        flags_ex2: row.get_like_cpp(22, "quest_template.FlagsEx2")?,
        special_flags: row.get_like_cpp(67, "quest_template_addon.SpecialFlags")?,
        reward_items: indexed_fields_like_cpp(row, [23, 27, 31, 35], "quest_template.RewardItem")?,
        reward_amounts: indexed_fields_like_cpp(
            row,
            [24, 28, 32, 36],
            "quest_template.RewardAmount",
        )?,
        reward_currencies: indexed_fields_like_cpp(
            row,
            [79, 81, 83, 85],
            "quest_template.RewardCurrencyID",
        )?,
        reward_currency_amounts: indexed_fields_like_cpp(
            row,
            [80, 82, 84, 86],
            "quest_template.RewardCurrencyQty",
        )?,
        item_drop: indexed_fields_like_cpp(row, [25, 29, 33, 37], "quest_template.ItemDrop")?,
        item_drop_quantity: indexed_fields_like_cpp(
            row,
            [26, 30, 34, 38],
            "quest_template.ItemDropQuantity",
        )?,
        log_title: row.get_string_like_cpp(39, "quest_template.LogTitle")?,
        log_description: row.get_string_like_cpp(40, "quest_template.LogDescription")?,
        quest_description: row.get_string_like_cpp(41, "quest_template.QuestDescription")?,
        area_description: row.get_string_like_cpp(42, "quest_template.AreaDescription")?,
        quest_completion_log: row.get_string_like_cpp(43, "quest_template.QuestCompletionLog")?,
        allowable_races: row.get_like_cpp(44, "quest_template.AllowableRaces")?,
        allowable_classes: row.get_like_cpp(45, "quest_template_addon.AllowableClasses")?,
        max_level: row.get_like_cpp(46, "quest_template_addon.MaxLevel")?,
        prev_quest_id: row.get_like_cpp(47, "quest_template_addon.PrevQuestID")?,
        next_quest_id: row.get_like_cpp(64, "quest_template_addon.NextQuestID")?,
        exclusive_group: row.get_like_cpp(65, "quest_template_addon.ExclusiveGroup")?,
        breadcrumb_for_quest_id: row
            .get_like_cpp(66, "quest_template_addon.BreadcrumbForQuestId")?,
        required_min_rep_faction: row
            .get_like_cpp(48, "quest_template_addon.RequiredMinRepFaction")?,
        required_min_rep_value: row.get_like_cpp(49, "quest_template_addon.RequiredMinRepValue")?,
        required_max_rep_faction: row
            .get_like_cpp(50, "quest_template_addon.RequiredMaxRepFaction")?,
        required_max_rep_value: row.get_like_cpp(51, "quest_template_addon.RequiredMaxRepValue")?,
        required_skill_id: row.get_like_cpp(114, "quest_template_addon.RequiredSkillID")?,
        required_skill_points: row.get_like_cpp(115, "quest_template_addon.RequiredSkillPoints")?,
        reward_choice_items,
        reward_choice_item_types: indexed_fields_like_cpp(
            row,
            [73, 74, 75, 76, 77, 78],
            "quest_reward_choice_items.Type",
        )?,
    })
}

fn map_quest_objective_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<QuestObjectivePersistenceRowLikeCpp> {
    Ok(QuestObjectivePersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "quest_objectives.ID")?,
        quest_id: row.get_like_cpp(1, "quest_objectives.QuestID")?,
        obj_type: row.get_like_cpp(2, "quest_objectives.Type")?,
        order: row.get_like_cpp(3, "quest_objectives.Order")?,
        storage_index: row.get_like_cpp(4, "quest_objectives.StorageIndex")?,
        object_id: row.get_like_cpp(5, "quest_objectives.ObjectID")?,
        amount: row.get_like_cpp(6, "quest_objectives.Amount")?,
        flags: row.get_like_cpp(7, "quest_objectives.Flags")?,
        flags2: row.get_like_cpp(8, "quest_objectives.Flags2")?,
        progress_bar_weight: row.get_like_cpp(9, "quest_objectives.ProgressBarWeight")?,
        description: row.get_string_like_cpp(10, "quest_objectives.Description")?,
        completion_effect: quest_objective_completion_effect_from_row_like_cpp(row, 11)?,
    })
}

fn map_u32_pair_row_like_cpp(
    row: &[NativeFieldLikeCpp],
    first_field: &str,
    second_field: &str,
) -> Result<(u32, u32)> {
    Ok((
        row.get_like_cpp(0, first_field)?,
        row.get_like_cpp(1, second_field)?,
    ))
}

pub struct MariaDbQuestCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
}

impl MariaDbQuestCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self { world_db }
    }

    async fn template_rows(&self) -> Result<Vec<QuestTemplatePersistenceRowLikeCpp>> {
        let stmt = self.world_db.prepare(WorldStatements::SEL_QUEST_TEMPLATE);
        let result = self.world_db.query(&stmt).await?;
        collect_rows_like_cpp(result, "quest_template", map_quest_template_row_like_cpp)
    }

    async fn special_flag_rows(&self) -> Result<Vec<(u32, u32)>> {
        let result = self
            .world_db
            .direct_query("SELECT ID, SpecialFlags FROM quest_template_addon")
            .await?;
        collect_rows_like_cpp(result, "quest_template_addon", |row| {
            map_u32_pair_row_like_cpp(
                row,
                "quest_template_addon.ID",
                "quest_template_addon.SpecialFlags",
            )
        })
    }

    async fn objective_rows(&self) -> Result<Vec<QuestObjectivePersistenceRowLikeCpp>> {
        let stmt = self.world_db.prepare(WorldStatements::SEL_QUEST_OBJECTIVES);
        let result = self.world_db.query(&stmt).await?;
        collect_rows_like_cpp(result, "quest_objectives", map_quest_objective_row_like_cpp)
    }

    async fn quest_pool_member_rows(&self) -> Result<Vec<QuestPoolMemberPersistenceRowLikeCpp>> {
        let result = self
            .world_db
            .direct_query(
                "SELECT qpm.questId, qpm.poolId, qpm.poolIndex, qpt.numActive \
                 FROM quest_pool_members qpm \
                 LEFT JOIN quest_pool_template qpt ON qpm.poolId = qpt.poolId",
            )
            .await?;
        collect_rows_like_cpp(result, "quest_pool_members", |row| {
            let pool_index: u8 = row.get_like_cpp(2, "quest_pool_members.poolIndex")?;
            Ok(QuestPoolMemberPersistenceRowLikeCpp {
                quest_id: row.get_like_cpp(0, "quest_pool_members.questId")?,
                pool_id: row.get_like_cpp(1, "quest_pool_members.poolId")?,
                pool_index: u32::from(pool_index),
                num_active: row.get_nullable_like_cpp(3, "quest_pool_template.numActive")?,
            })
        })
    }

    async fn pairs(&self, statement: WorldStatements, table: &str) -> Result<Vec<(u32, u32)>> {
        let stmt = self.world_db.prepare(statement);
        let result = self.world_db.query(&stmt).await?;
        collect_rows_like_cpp(result, table, |row| {
            map_u32_pair_row_like_cpp(row, &format!("{table}.col0"), &format!("{table}.col1"))
        })
    }
}

fn quest_objective_completion_effect_from_row_like_cpp(
    row: &[NativeFieldLikeCpp],
    first_column: usize,
) -> Result<Option<QuestObjectiveActionPersistenceRowLikeCpp>> {
    let game_event_id = row.get_nullable_like_cpp(
        first_column,
        "quest_objectives_completion_effect.GameEventID",
    )?;
    let spell_id = row.get_nullable_like_cpp(
        first_column + 1,
        "quest_objectives_completion_effect.SpellID",
    )?;
    let conversation_id = row.get_nullable_like_cpp(
        first_column + 2,
        "quest_objectives_completion_effect.ConversationID",
    )?;
    let update_phase_shift = row.get_nullable_bool_like_cpp(
        first_column + 3,
        "quest_objectives_completion_effect.UpdatePhaseShift",
    )?;
    let update_zone_auras = row.get_nullable_bool_like_cpp(
        first_column + 4,
        "quest_objectives_completion_effect.UpdateZoneAuras",
    )?;
    Ok(quest_objective_completion_action_like_cpp(
        game_event_id,
        spell_id,
        conversation_id,
        update_phase_shift,
        update_zone_auras,
    ))
}

fn quest_objective_completion_action_like_cpp(
    game_event_id: Option<u32>,
    spell_id: Option<u32>,
    conversation_id: Option<u32>,
    update_phase_shift: Option<bool>,
    update_zone_auras: Option<bool>,
) -> Option<QuestObjectiveActionPersistenceRowLikeCpp> {
    if game_event_id.is_none()
        && spell_id.is_none()
        && conversation_id.is_none()
        && update_phase_shift.is_none()
        && update_zone_auras.is_none()
    {
        return None;
    }
    Some(QuestObjectiveActionPersistenceRowLikeCpp {
        game_event_id,
        spell_id,
        conversation_id,
        update_phase_shift: update_phase_shift.unwrap_or(false),
        update_zone_auras: update_zone_auras.unwrap_or(false),
    })
}

impl QuestCatalogPersistencePortLikeCpp for MariaDbQuestCatalogPersistenceAdapterLikeCpp {
    fn load_quest_template_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        QuestCatalogLoadOutcomeLikeCpp<QuestTemplatePersistenceRowLikeCpp>,
    > {
        Box::pin(async move { outcome(self.template_rows().await) })
    }

    fn load_quest_special_flag_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
        Box::pin(async move { outcome(self.special_flag_rows().await) })
    }

    fn load_seasonal_quest_relation_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
        Box::pin(async move {
            outcome(
                self.pairs(
                    WorldStatements::SEL_GAME_EVENT_SEASONAL_QUEST_RELATIONS,
                    "game_event_seasonal_questrelation",
                )
                .await,
            )
        })
    }

    fn load_quest_objective_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        QuestCatalogLoadOutcomeLikeCpp<QuestObjectivePersistenceRowLikeCpp>,
    > {
        Box::pin(async move { outcome(self.objective_rows().await) })
    }

    fn load_creature_quest_starter_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
        Box::pin(async move {
            outcome(
                self.pairs(WorldStatements::SEL_QUEST_STARTERS, "creature_queststarter")
                    .await,
            )
        })
    }

    fn load_creature_quest_ender_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
        Box::pin(async move {
            outcome(
                self.pairs(WorldStatements::SEL_QUEST_ENDERS, "creature_questender")
                    .await,
            )
        })
    }

    fn load_gameobject_quest_starter_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
        Box::pin(async move {
            outcome(
                self.pairs(
                    WorldStatements::SEL_GAMEOBJECT_QUEST_STARTERS,
                    "gameobject_queststarter",
                )
                .await,
            )
        })
    }

    fn load_gameobject_quest_ender_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, QuestCatalogLoadOutcomeLikeCpp<(u32, u32)>> {
        Box::pin(async move {
            outcome(
                self.pairs(
                    WorldStatements::SEL_GAMEOBJECT_QUEST_ENDERS,
                    "gameobject_questender",
                )
                .await,
            )
        })
    }

    fn load_quest_pool_member_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        QuestCatalogLoadOutcomeLikeCpp<QuestPoolMemberPersistenceRowLikeCpp>,
    > {
        Box::pin(async move { outcome(self.quest_pool_member_rows().await) })
    }
}

fn outcome<T>(result: Result<Vec<T>>) -> QuestCatalogLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => QuestCatalogLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => QuestCatalogLoadOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatementDef;

    #[test]
    fn objective_query_joins_cpp_completion_effects_like_cpp() {
        assert_eq!(
            WorldStatements::SEL_QUEST_OBJECTIVES.sql(),
            "SELECT qo.ID, qo.QuestID, qo.Type, qo.`Order`, qo.StorageIndex, qo.ObjectID, qo.Amount, qo.Flags, qo.Flags2, qo.ProgressBarWeight, qo.Description, qoce.GameEventID, qoce.SpellID, qoce.ConversationID, qoce.UpdatePhaseShift, qoce.UpdateZoneAuras FROM quest_objectives qo LEFT JOIN quest_objectives_completion_effect qoce ON qo.ID = qoce.ObjectiveID ORDER BY qo.QuestID, qo.`Order`"
        );
    }

    #[test]
    fn completion_effect_requires_one_nonnull_value_but_preserves_false_and_zero_like_cpp() {
        assert!(quest_objective_completion_action_like_cpp(None, None, None, None, None).is_none());
        let effect = quest_objective_completion_action_like_cpp(
            Some(0),
            None,
            None,
            Some(false),
            Some(false),
        )
        .expect("nonnull false and zero values still define an action");
        assert_eq!(effect.game_event_id, Some(0));
        assert!(!effect.update_phase_shift);
        assert!(!effect.update_zone_auras);
    }

    #[test]
    fn quest_template_and_objective_mappers_decode_schema_widths_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        let mut fields = vec![Native::UInt32(0); 116];
        fields[0] = Native::UInt32(101);
        fields[1] = Native::UInt8(2);
        fields[2] = Native::Int32(12);
        fields[3] = Native::Int32(60);
        fields[5] = Native::Int32(10);
        fields[6] = Native::Int16(-21);
        fields[7] = Native::UInt16(1);
        fields[8] = Native::UInt8(3);
        fields[11] = Native::Float(1.5);
        fields[13] = Native::Float(2.0);
        for text_col in 39..=43 {
            fields[text_col] = Native::Text(format!("t{text_col}"));
        }
        fields[44] = Native::Int64(-1); // AllowableRaces = all races bitmask
        fields[45] = Native::UInt64(0x1FF); // CAST(COALESCE(AllowableClasses, 0) AS UNSIGNED)
        fields[46] = Native::UInt64(80); // CAST(COALESCE(MaxLevel, 0) AS UNSIGNED)
        fields[47] = Native::Int64(-5); // CAST(COALESCE(PrevQuestID, 0) AS SIGNED)
        let row = map_quest_template_row_like_cpp(&fields).unwrap();
        assert_eq!(row.id, 101);
        assert_eq!(row.allowable_races, u64::MAX);
        assert_eq!(row.allowable_classes, 0x1FF);
        assert_eq!(row.max_level, 80);
        assert_eq!(row.prev_quest_id, -5);

        fields[46] = Native::UInt64(300);
        assert!(map_quest_template_row_like_cpp(&fields).is_err());

        let objective = map_quest_objective_row_like_cpp(&[
            Native::UInt32(1),
            Native::UInt32(101),
            Native::UInt8(0),
            Native::UInt8(0),
            Native::Int8(0),
            Native::Int32(42),
            Native::Int32(5),
            Native::UInt32(0),
            Native::UInt32(0),
            Native::Float(1.0),
            Native::Null,
            Native::Int32(9),
            Native::Null,
            Native::Null,
            Native::Int8(1),
            Native::Int8(0),
        ])
        .unwrap();
        let effect = objective.completion_effect.unwrap();
        assert_eq!(effect.game_event_id, Some(9));
        assert!(effect.update_phase_shift);
        assert!(!effect.update_zone_auras);
    }
}
