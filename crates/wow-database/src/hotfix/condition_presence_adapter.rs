//! MariaDB adapter for effective PlayerCondition and UnitCondition ID presence.

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use wow_persistence::{
    ConditionPresenceLoadOutcome, ConditionPresencePersistencePort, ConditionPresenceRows,
    PersistenceFutureLikeCpp, UnitConditionHotfixRowLikeCpp,
};

use crate::field_like_cpp::{FieldNumberLikeCpp, NativeFieldLikeCpp};
use crate::{HotfixDatabase, PreparedStatement, SqlResult};

const PLAYER_CONDITION_IDS_SQL: &str =
    "SELECT ID FROM player_condition WHERE (`VerifiedBuild` > 0) = ?";
const UNIT_CONDITION_IDS_SQL: &str =
    "SELECT ID FROM unit_condition WHERE (`VerifiedBuild` > 0) = ?";
const UNIT_CONDITION_ROWS_SQL: &str = "SELECT ID, Flags, \
    Variable1, Variable2, Variable3, Variable4, Variable5, Variable6, Variable7, Variable8, \
    Op1, Op2, Op3, Op4, Op5, Op6, Op7, Op8, \
    Value1, Value2, Value3, Value4, Value5, Value6, Value7, Value8 \
    FROM unit_condition WHERE (`VerifiedBuild` > 0) = ?";

// DB2StorageBase::LoadFromDB calls Load(false) then Load(true), and
// DB2DatabaseLoader::Load binds !custom: official VerifiedBuild=true first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConditionTable {
    Player,
    Unit,
}

const QUERY_PLAN: [(ConditionTable, bool); 4] = [
    (ConditionTable::Player, true),
    (ConditionTable::Player, false),
    (ConditionTable::Unit, true),
    (ConditionTable::Unit, false),
];

fn query_sql(table: ConditionTable) -> &'static str {
    match table {
        ConditionTable::Player => PLAYER_CONDITION_IDS_SQL,
        ConditionTable::Unit => UNIT_CONDITION_IDS_SQL,
    }
}

fn query_statement(table: ConditionTable, official: bool) -> PreparedStatement {
    let mut statement = PreparedStatement::new(query_sql(table));
    statement.set_bool(0, official);
    statement
}

fn condition_id_from_columns(columns: Vec<NativeFieldLikeCpp>, field: &'static str) -> Result<u32> {
    match columns.as_slice() {
        [] => bail!("missing {field} SQL ID column"),
        [NativeFieldLikeCpp::Null] => bail!("{field} SQL ID column is NULL"),
        [
            integer @ (NativeFieldLikeCpp::Int8(_)
            | NativeFieldLikeCpp::UInt8(_)
            | NativeFieldLikeCpp::Int16(_)
            | NativeFieldLikeCpp::UInt16(_)
            | NativeFieldLikeCpp::Int32(_)
            | NativeFieldLikeCpp::UInt32(_)
            | NativeFieldLikeCpp::Int64(_)
            | NativeFieldLikeCpp::UInt64(_)),
        ] => <u32 as FieldNumberLikeCpp>::cast_like_cpp(integer).with_context(|| {
            format!("{field} SQL ID does not round-trip through the C++ uint32 conversion")
        }),
        [
            NativeFieldLikeCpp::Float(_)
            | NativeFieldLikeCpp::Double(_)
            | NativeFieldLikeCpp::Text(_)
            | NativeFieldLikeCpp::Unsupported(_),
        ] => {
            bail!("{field} SQL ID is not an integer column")
        }
        _ => bail!(
            "{field} query returned {} columns; expected only ID",
            columns.len()
        ),
    }
}

fn condition_id(result: &SqlResult, field: &'static str) -> Result<u32> {
    condition_id_from_columns(
        result
            .native_row_like_cpp()
            .with_context(|| format!("failed to decode {field} SQL row"))?,
        field,
    )
}

async fn load_rows(db: &HotfixDatabase) -> Result<ConditionPresenceRows> {
    let mut rows = ConditionPresenceRows::default();
    for (table, official) in QUERY_PLAN {
        let field = match table {
            ConditionTable::Player => "PlayerCondition.ID",
            ConditionTable::Unit => "UnitCondition.ID",
        };
        let statement = query_statement(table, official);
        let mut result = db
            .query(&statement)
            .await
            .with_context(|| format!("failed to query {field} VerifiedBuild={official}"))?;
        if result.is_empty() {
            continue;
        }
        loop {
            let id = condition_id(&result, field)?;
            match table {
                ConditionTable::Player => rows.player_condition_ids.push(id),
                ConditionTable::Unit => rows.unit_condition_ids.push(id),
            }
            if !result.next_row() {
                break;
            }
        }
    }
    for official in [true, false] {
        let mut stmt = PreparedStatement::new(UNIT_CONDITION_ROWS_SQL);
        stmt.set_bool(0, official);
        if let Ok(mut result) = db.query(&stmt).await
            && !result.is_empty()
        {
            loop {
                if let Ok(cols) = result.native_row_like_cpp()
                    && cols.len() >= 26
                    && let Some(id) = <u32 as FieldNumberLikeCpp>::cast_like_cpp(&cols[0])
                {
                    let flags = <u8 as FieldNumberLikeCpp>::cast_like_cpp(&cols[1]).unwrap_or(0);
                    let mut variable = [0u8; 8];
                    let mut op = [0i8; 8];
                    let mut value = [0i32; 8];
                    for i in 0..8 {
                        variable[i] =
                            <u8 as FieldNumberLikeCpp>::cast_like_cpp(&cols[2 + i]).unwrap_or(0);
                        op[i] =
                            <i8 as FieldNumberLikeCpp>::cast_like_cpp(&cols[10 + i]).unwrap_or(0);
                        value[i] =
                            <i32 as FieldNumberLikeCpp>::cast_like_cpp(&cols[18 + i]).unwrap_or(0);
                    }
                    rows.unit_condition_rows
                        .push(UnitConditionHotfixRowLikeCpp {
                            id,
                            flags,
                            variable,
                            op,
                            value,
                        });
                }
                if !result.next_row() {
                    break;
                }
            }
        }
    }
    Ok(rows)
}

pub struct MariaDbConditionPresencePersistenceAdapter {
    hotfix_db: Arc<HotfixDatabase>,
}

impl MariaDbConditionPresencePersistenceAdapter {
    pub fn new(hotfix_db: Arc<HotfixDatabase>) -> Self {
        Self { hotfix_db }
    }
}

impl ConditionPresencePersistencePort for MariaDbConditionPresencePersistenceAdapter {
    fn load_condition_presence_rows(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, ConditionPresenceLoadOutcome> {
        Box::pin(async move {
            match load_rows(&self.hotfix_db).await {
                Ok(rows) => ConditionPresenceLoadOutcome::Loaded(rows),
                Err(error) => ConditionPresenceLoadOutcome::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}

#[cfg(test)]
#[path = "condition_presence_adapter/tests.rs"]
mod tests;
