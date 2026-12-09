//! MariaDB adapter for ConditionMgr and DisableMgr startup rows.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    ConditionDisableCatalogPersistencePortLikeCpp, ConditionDisableRowsLoadOutcomeLikeCpp,
    ConditionPersistenceRowLikeCpp, DisablePersistenceRowLikeCpp, PersistenceFutureLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{WorldDatabase, WorldStatements};

fn map_condition_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<ConditionPersistenceRowLikeCpp> {
    Ok(ConditionPersistenceRowLikeCpp {
        source_type_or_reference_id: row.get_like_cpp(0, "conditions.SourceTypeOrReferenceId")?,
        source_group: row.get_like_cpp(1, "conditions.SourceGroup")?,
        source_entry: row.get_like_cpp(2, "conditions.SourceEntry")?,
        source_id: row.get_like_cpp(3, "conditions.SourceId")?,
        else_group: row.get_like_cpp(4, "conditions.ElseGroup")?,
        condition_type_or_reference: row.get_like_cpp(5, "conditions.ConditionTypeOrReference")?,
        condition_target: row.get_like_cpp(6, "conditions.ConditionTarget")?,
        condition_value1: row.get_like_cpp(7, "conditions.ConditionValue1")?,
        condition_value2: row.get_like_cpp(8, "conditions.ConditionValue2")?,
        condition_value3: row.get_like_cpp(9, "conditions.ConditionValue3")?,
        condition_string_value1: row.get_string_like_cpp(10, "conditions.ConditionStringValue1")?,
        negative_condition: row.get_bool_like_cpp(11, "conditions.NegativeCondition")?,
        error_type: row.get_like_cpp(12, "conditions.ErrorType")?,
        error_text_id: row.get_like_cpp(13, "conditions.ErrorTextId")?,
        script_name: row.get_string_like_cpp(14, "conditions.ScriptName")?,
    })
}

fn map_disable_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<DisablePersistenceRowLikeCpp> {
    Ok(DisablePersistenceRowLikeCpp {
        source_type: row.get_like_cpp(0, "disables.sourceType")?,
        entry: row.get_like_cpp(1, "disables.entry")?,
        flags: row.get_like_cpp(2, "disables.flags")?,
        params_0: row.get_string_like_cpp(3, "disables.params_0")?,
        params_1: row.get_string_like_cpp(4, "disables.params_1")?,
    })
}

pub struct MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
}

impl MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self { world_db }
    }

    async fn condition_rows(&self) -> Result<Vec<ConditionPersistenceRowLikeCpp>> {
        let stmt = self.world_db.prepare(WorldStatements::SEL_CONDITIONS);
        let result = self.world_db.query(&stmt).await?;
        collect_rows_like_cpp(result, "conditions", map_condition_row_like_cpp)
    }

    async fn disable_rows(&self) -> Result<Vec<DisablePersistenceRowLikeCpp>> {
        let result = self
            .world_db
            .direct_query("SELECT sourceType, entry, flags, params_0, params_1 FROM disables")
            .await?;
        collect_rows_like_cpp(result, "disables", map_disable_row_like_cpp)
    }
}

fn outcome<T>(result: Result<T>) -> ConditionDisableRowsLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => ConditionDisableRowsLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => ConditionDisableRowsLoadOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

impl ConditionDisableCatalogPersistencePortLikeCpp
    for MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp
{
    fn load_condition_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        ConditionDisableRowsLoadOutcomeLikeCpp<Vec<ConditionPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move { outcome(self.condition_rows().await) })
    }
    fn load_disable_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        ConditionDisableRowsLoadOutcomeLikeCpp<Vec<DisablePersistenceRowLikeCpp>>,
    > {
        Box::pin(async move { outcome(self.disable_rows().await) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatementDef;

    #[test]
    fn condition_and_disable_row_mappers_decode_schema_widths_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        assert!(
            WorldStatements::SEL_CONDITIONS
                .sql()
                .contains("FROM conditions")
        );

        let condition = map_condition_row_like_cpp(&[
            Native::Int32(15),
            Native::UInt32(200),
            Native::Int32(-5000044),
            Native::Int32(11),
            Native::UInt32(0),
            Native::Int32(8),
            Native::UInt8(0),
            Native::UInt32(101),
            Native::UInt32(202),
            Native::UInt32(303),
            Native::Text("str".into()),
            Native::UInt8(1),
            Native::UInt32(4),
            Native::UInt32(5),
            Native::Text("cond_script".into()),
        ])
        .unwrap();
        assert_eq!(condition.source_entry, -5000044);
        assert_eq!(condition.source_id, 11);
        assert!(condition.negative_condition);

        // Out-of-range SourceId fails closed under C++ Field::GetUInt32.
        assert!(
            map_condition_row_like_cpp(&[
                Native::Int32(15),
                Native::UInt32(200),
                Native::Int32(1),
                Native::Int64(-1),
                Native::UInt32(0),
                Native::Int32(8),
                Native::UInt8(0),
                Native::UInt32(0),
                Native::UInt32(0),
                Native::UInt32(0),
                Native::Text(String::new()),
                Native::UInt8(0),
                Native::UInt32(0),
                Native::UInt32(0),
                Native::Text(String::new()),
            ])
            .is_err()
        );

        let disable = map_disable_row_like_cpp(&[
            Native::UInt32(0),
            Native::UInt32(12345),
            Native::Int16(64),
            Native::Text("p0".into()),
            Native::Text("p1".into()),
        ])
        .unwrap();
        assert_eq!(disable.flags, 64);
        assert!(
            map_disable_row_like_cpp(&[
                Native::UInt32(0),
                Native::UInt32(12345),
                Native::UInt32(70_000),
                Native::Text(String::new()),
                Native::Text(String::new()),
            ])
            .is_err()
        );
    }
}
