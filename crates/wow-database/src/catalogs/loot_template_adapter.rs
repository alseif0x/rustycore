//! MariaDB adapter for the on-demand C++ LootStore source tables.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    LootConditionPersistenceRowLikeCpp, LootTemplateCatalogOutcomeLikeCpp,
    LootTemplateCatalogPersistencePortLikeCpp, LootTemplatePersistenceRowLikeCpp,
    LootTemplateTablePersistenceLikeCpp, PersistenceFutureLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{PreparedStatement, WorldDatabase, WorldStatements};

fn loot_template_statement_like_cpp(
    table: LootTemplateTablePersistenceLikeCpp,
    entry: u32,
) -> PreparedStatement {
    let statement = match table {
        LootTemplateTablePersistenceLikeCpp::Item => WorldStatements::SEL_ITEM_LOOT_TEMPLATE_ROWS,
        LootTemplateTablePersistenceLikeCpp::Disenchant => {
            WorldStatements::SEL_DISENCHANT_LOOT_TEMPLATE_ROWS
        }
        LootTemplateTablePersistenceLikeCpp::Reference => {
            WorldStatements::SEL_REFERENCE_LOOT_TEMPLATE_ROWS
        }
    };
    let mut statement = PreparedStatement::for_statement(statement);
    statement.set_u32(0, entry);
    statement
}

fn loot_condition_statement_like_cpp(
    source_type: i32,
    source_group: u32,
    source_entry: u32,
) -> PreparedStatement {
    let mut statement =
        PreparedStatement::for_statement(WorldStatements::SEL_LOOT_TEMPLATE_CONDITION_ROWS);
    statement.set_i32(0, source_type);
    statement.set_u32(1, source_group);
    statement.set_u32(2, source_entry);
    statement
}

fn map_loot_template_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<LootTemplatePersistenceRowLikeCpp> {
    Ok(LootTemplatePersistenceRowLikeCpp {
        item_id: row.get_like_cpp(0, "loot_template.Item")?,
        reference: row.get_like_cpp(1, "loot_template.Reference")?,
        chance: row.get_like_cpp(2, "loot_template.Chance")?,
        needs_quest: row.get_bool_like_cpp(3, "loot_template.QuestRequired")?,
        loot_mode: row.get_like_cpp(4, "loot_template.LootMode")?,
        group_id: row.get_like_cpp(5, "loot_template.GroupId")?,
        min_count: row.get_like_cpp(6, "loot_template.MinCount")?,
        max_count: row.get_like_cpp(7, "loot_template.MaxCount")?,
    })
}

fn map_loot_condition_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<LootConditionPersistenceRowLikeCpp> {
    Ok(LootConditionPersistenceRowLikeCpp {
        else_group: row.get_like_cpp(0, "conditions.ElseGroup")?,
        condition_type_or_reference: row.get_like_cpp(1, "conditions.ConditionTypeOrReference")?,
        condition_target: row.get_like_cpp(2, "conditions.ConditionTarget")?,
        value1: row.get_like_cpp(3, "conditions.ConditionValue1")?,
        value2: row.get_like_cpp(4, "conditions.ConditionValue2")?,
        value3: row.get_like_cpp(5, "conditions.ConditionValue3")?,
        string_value1: row.get_string_like_cpp(6, "conditions.ConditionStringValue1")?,
        negative: row.get_bool_like_cpp(7, "conditions.NegativeCondition")?,
        script_name: row.get_string_like_cpp(8, "conditions.ScriptName")?,
    })
}

pub struct MariaDbLootTemplateCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
}

impl MariaDbLootTemplateCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self { world_db }
    }
}

impl LootTemplateCatalogPersistencePortLikeCpp
    for MariaDbLootTemplateCatalogPersistenceAdapterLikeCpp
{
    fn load_loot_template_rows_like_cpp(
        &self,
        table: LootTemplateTablePersistenceLikeCpp,
        entry: u32,
    ) -> PersistenceFutureLikeCpp<
        '_,
        LootTemplateCatalogOutcomeLikeCpp<LootTemplatePersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            let statement = loot_template_statement_like_cpp(table, entry);
            let result = match self.world_db.query(&statement).await {
                Ok(result) => result,
                Err(error) => {
                    return LootTemplateCatalogOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            match collect_rows_like_cpp(result, "loot_template", map_loot_template_row_like_cpp) {
                Ok(rows) => LootTemplateCatalogOutcomeLikeCpp::Loaded(rows),
                Err(error) => LootTemplateCatalogOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_loot_condition_rows_like_cpp(
        &self,
        source_type: i32,
        source_group: u32,
        source_entry: u32,
    ) -> PersistenceFutureLikeCpp<
        '_,
        LootTemplateCatalogOutcomeLikeCpp<LootConditionPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            let statement =
                loot_condition_statement_like_cpp(source_type, source_group, source_entry);
            let result = match self.world_db.query(&statement).await {
                Ok(result) => result,
                Err(error) => {
                    return LootTemplateCatalogOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            match collect_rows_like_cpp(result, "loot_conditions", map_loot_condition_row_like_cpp)
            {
                Ok(rows) => LootTemplateCatalogOutcomeLikeCpp::Loaded(rows),
                Err(error) => LootTemplateCatalogOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SqlParam, StatementDef};

    #[test]
    fn loot_catalog_preserves_statement_identity_and_bind_order_like_cpp() {
        let item = loot_template_statement_like_cpp(LootTemplateTablePersistenceLikeCpp::Item, 7);
        assert_eq!(
            item.sql(),
            WorldStatements::SEL_ITEM_LOOT_TEMPLATE_ROWS.sql()
        );
        assert_eq!(item.params(), [SqlParam::U32(7)]);

        let condition = loot_condition_statement_like_cpp(-9, 10, 11);
        assert_eq!(
            condition.sql(),
            WorldStatements::SEL_LOOT_TEMPLATE_CONDITION_ROWS.sql()
        );
        assert_eq!(
            condition.params(),
            [SqlParam::I32(-9), SqlParam::U32(10), SqlParam::U32(11)]
        );
    }

    #[test]
    fn loot_row_mappers_decode_schema_widths_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        let loot = map_loot_template_row_like_cpp(&[
            Native::UInt32(1234),
            Native::UInt32(0),
            Native::Float(25.5),
            Native::Int8(1),
            Native::UInt16(1),
            Native::UInt8(2),
            Native::UInt8(1),
            Native::UInt8(3),
        ])
        .unwrap();
        assert_eq!(loot.item_id, 1234);
        assert!(loot.needs_quest);
        assert_eq!(loot.max_count, 3);
        assert!(
            map_loot_template_row_like_cpp(&[
                Native::Int64(-1),
                Native::UInt32(0),
                Native::Float(1.0),
                Native::Int8(0),
                Native::UInt16(1),
                Native::UInt8(0),
                Native::UInt8(1),
                Native::UInt8(1),
            ])
            .is_err()
        );

        let cond = map_loot_condition_row_like_cpp(&[
            Native::UInt32(1),
            Native::Int32(8),
            Native::UInt8(0),
            Native::UInt32(100),
            Native::UInt32(0),
            Native::UInt32(0),
            Native::Text(String::new()),
            Native::UInt8(1),
            Native::Text("cond_script".into()),
        ])
        .unwrap();
        assert_eq!(cond.condition_type_or_reference, 8);
        assert!(cond.negative);
        assert_eq!(cond.script_name, "cond_script");
        assert!(
            map_loot_condition_row_like_cpp(&[
                Native::UInt32(1),
                Native::Int32(8),
                Native::UInt8(0),
                Native::UInt32(100),
                Native::UInt32(0),
                Native::UInt32(0),
                Native::Int32(5),
                Native::UInt8(0),
                Native::Text(String::new()),
            ])
            .is_err()
        );
    }
}
