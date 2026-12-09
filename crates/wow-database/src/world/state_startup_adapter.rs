//! MariaDB adapter for WorldState templates and saved values at startup.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    PersistenceFutureLikeCpp, WorldStateSavedValuePersistenceRowLikeCpp,
    WorldStateStartupCatalogLikeCpp, WorldStateStartupLoadOutcomeLikeCpp,
    WorldStateStartupPersistencePortLikeCpp, WorldStateTemplatePersistenceRowLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{CharStatements, CharacterDatabase, WorldDatabase, WorldStatements};

fn map_world_state_template_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<WorldStateTemplatePersistenceRowLikeCpp> {
    Ok(WorldStateTemplatePersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "world_state.ID")?,
        default_value: row.get_like_cpp(1, "world_state.DefaultValue")?,
        map_ids_csv: row.get_string_like_cpp(2, "world_state.MapIDs")?,
        area_ids_csv: row.get_string_like_cpp(3, "world_state.AreaIDs")?,
        script_name: row.get_string_like_cpp(4, "world_state.ScriptName")?,
    })
}

fn map_world_state_saved_value_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<WorldStateSavedValuePersistenceRowLikeCpp> {
    Ok(WorldStateSavedValuePersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "world_state_value.Id")?,
        value: row.get_like_cpp(1, "world_state_value.Value")?,
    })
}

async fn load_world_then_character_rows_like_cpp(
    world_db: &WorldDatabase,
    character_db: &CharacterDatabase,
) -> Result<WorldStateStartupCatalogLikeCpp> {
    let result = world_db
        .query(&world_db.prepare(WorldStatements::SEL_WORLD_STATES))
        .await?;
    let templates =
        collect_rows_like_cpp(result, "world_state", map_world_state_template_row_like_cpp)?;

    let result = character_db
        .query(&character_db.prepare(CharStatements::SEL_WORLD_STATE_VALUES))
        .await?;
    let saved_values = collect_rows_like_cpp(
        result,
        "world_state_value",
        map_world_state_saved_value_row_like_cpp,
    )?;

    Ok(WorldStateStartupCatalogLikeCpp {
        templates,
        saved_values,
    })
}

pub struct MariaDbWorldStateStartupPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
    character_db: Arc<CharacterDatabase>,
}

impl MariaDbWorldStateStartupPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>, character_db: Arc<CharacterDatabase>) -> Self {
        Self {
            world_db,
            character_db,
        }
    }
}

impl WorldStateStartupPersistencePortLikeCpp for MariaDbWorldStateStartupPersistenceAdapterLikeCpp {
    fn load_world_then_character_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, WorldStateStartupLoadOutcomeLikeCpp> {
        Box::pin(async move {
            match load_world_then_character_rows_like_cpp(&self.world_db, &self.character_db).await
            {
                Ok(catalog) => WorldStateStartupLoadOutcomeLikeCpp::Loaded(catalog),
                Err(error) => WorldStateStartupLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatementDef;

    #[test]
    fn world_state_startup_keeps_world_then_characters_statement_order() {
        assert_eq!(
            [
                WorldStatements::SEL_WORLD_STATES.sql(),
                CharStatements::SEL_WORLD_STATE_VALUES.sql(),
            ],
            [
                "SELECT ID, DefaultValue, MapIDs, AreaIDs, ScriptName FROM world_state",
                "SELECT Id, Value FROM world_state_value",
            ]
        );
    }

    #[test]
    fn world_state_row_mappers_decode_null_csvs_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        assert_eq!(
            map_world_state_template_row_like_cpp(&[
                Native::Int32(4321),
                Native::Int32(-7),
                Native::Null,
                Native::Text("14,15".into()),
                Native::Text("ws_script".into()),
            ])
            .unwrap(),
            WorldStateTemplatePersistenceRowLikeCpp {
                id: 4321,
                default_value: -7,
                map_ids_csv: String::new(),
                area_ids_csv: "14,15".into(),
                script_name: "ws_script".into(),
            }
        );
        assert!(
            map_world_state_template_row_like_cpp(&[
                Native::Int32(1),
                Native::Int32(0),
                Native::Int32(99),
                Native::Null,
                Native::Text(String::new()),
            ])
            .is_err()
        );
        assert_eq!(
            map_world_state_saved_value_row_like_cpp(&[Native::Int32(4321), Native::Int32(12)])
                .unwrap(),
            WorldStateSavedValuePersistenceRowLikeCpp {
                id: 4321,
                value: 12,
            }
        );
        assert!(
            map_world_state_saved_value_row_like_cpp(&[
                Native::Unsupported("NEWDECIMAL".into()),
                Native::Int32(12),
            ])
            .is_err()
        );
    }
}
