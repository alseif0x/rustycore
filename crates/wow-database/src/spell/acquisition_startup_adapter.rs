//! MariaDB adapter for the complete spell-acquisition startup source family.

mod checked_rows;

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    BattlePetSpeciesHotfixPersistenceRowLikeCpp, PersistenceFutureLikeCpp,
    ServersideSpellEffectPersistenceRowLikeCpp, ServersideSpellPersistenceRowLikeCpp,
    SpellAcquisitionHotfixPersistenceRowLikeCpp, SpellAcquisitionHotfixTablePersistenceLikeCpp,
    SpellAcquisitionStartupLoadOutcomeLikeCpp, SpellAcquisitionStartupPersistencePortLikeCpp,
    SpellCustomAttributePersistenceRowLikeCpp, SpellEffectHotfixPersistenceRowLikeCpp,
    SpellLearnSpellHotfixPersistenceRowLikeCpp, SpellLearnSpellWorldPersistenceRowLikeCpp,
    SpellLevelsHotfixPersistenceRowLikeCpp, SpellMiscHotfixPersistenceRowLikeCpp,
    SpellReagentsCurrencyPersistenceRowLikeCpp, SpellReagentsPersistenceRowLikeCpp,
    SummonPropertiesHotfixPersistenceRowLikeCpp, TalentHotfixPersistenceRowLikeCpp,
    TrainerSpellAuditPersistenceCatalogLikeCpp,
};

use crate::field_like_cpp::{FieldNumberLikeCpp, FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{HotfixDatabase, HotfixStatements, WorldDatabase, WorldStatements};

const SPELL_EFFECT_SQL: &str = concat!(
    "SELECT ID, DifficultyID, EffectIndex, Effect, EffectBasePoints, EffectDieSides, ",
    "EffectTriggerSpell, EffectMiscValue1, EffectMiscValue2, ImplicitTarget1, ",
    "ImplicitTarget2, Coefficient, Variance, SpellID, EffectChainTargets, ",
    "EffectPointsPerResource, EffectRealPointsPerLevel, EffectItemType, EffectAura, EffectMechanic, EffectAttributes FROM spell_effect ",
    "WHERE (`VerifiedBuild` > 0) = ?"
);
const SPELL_LEARN_SPELL_SQL: &str = "SELECT ID, SpellID, LearnSpellID, OverridesSpellID FROM spell_learn_spell WHERE (`VerifiedBuild` > 0) = ?";
const SPELL_MISC_SQL: &str = "SELECT ID, Attributes1, Attributes2, DifficultyID, ShowFutureSpellPlayerConditionID, SpellID FROM spell_misc WHERE (`VerifiedBuild` > 0) = ?";
const SPELL_LEVELS_SQL: &str = "SELECT ID, DifficultyID, BaseLevel, SpellLevel, SpellID FROM spell_levels WHERE (`VerifiedBuild` > 0) = ?";
const TALENT_SQL: &str = concat!(
    "SELECT ID, SpellRank1, SpellRank2, SpellRank3, SpellRank4, SpellRank5, ",
    "SpellRank6, SpellRank7, SpellRank8, SpellRank9 FROM talent WHERE (`VerifiedBuild` > 0) = ?"
);
const SUMMON_PROPERTIES_SQL: &str =
    "SELECT ID, Slot, Flags1 FROM summon_properties WHERE (`VerifiedBuild` > 0) = ?";
const BATTLE_PET_SPECIES_SQL: &str =
    "SELECT ID, CreatureID FROM battle_pet_species WHERE (`VerifiedBuild` > 0) = ?";
const SPELL_REAGENTS_SQL: &str = concat!(
    "SELECT ID, SpellID, Reagent1, Reagent2, Reagent3, Reagent4, ",
    "Reagent5, Reagent6, Reagent7, Reagent8, ReagentCount1, ReagentCount2, ",
    "ReagentCount3, ReagentCount4, ReagentCount5, ReagentCount6, ",
    "ReagentCount7, ReagentCount8 FROM spell_reagents WHERE (`VerifiedBuild` > 0) = ?"
);
const SPELL_REAGENTS_CURRENCY_SQL: &str = "SELECT ID, SpellID, CurrencyTypesID, CurrencyCount FROM spell_reagents_currency WHERE (`VerifiedBuild` > 0) = ?";

fn numeric_array_like_cpp<T: FieldNumberLikeCpp, const N: usize>(
    row: &[NativeFieldLikeCpp],
    first_column: usize,
    field: &str,
) -> Result<[T; N]> {
    let mut values = [T::default(); N];
    for (index, value) in values.iter_mut().enumerate() {
        *value = row.get_like_cpp(first_column + index, &format!("{field}{}", index + 1))?;
    }
    Ok(values)
}

fn f32_bits_like_cpp(
    row: &[NativeFieldLikeCpp],
    column: usize,
    field: &str,
) -> Result<Option<u32>> {
    Ok(row
        .get_nullable_like_cpp::<f32>(column, field)?
        .map(f32::to_bits))
}

fn hotfix_sql_like_cpp(table: SpellAcquisitionHotfixTablePersistenceLikeCpp) -> &'static str {
    match table {
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellEffect => SPELL_EFFECT_SQL,
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLearnSpell => SPELL_LEARN_SPELL_SQL,
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc => SPELL_MISC_SQL,
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLevels => SPELL_LEVELS_SQL,
        SpellAcquisitionHotfixTablePersistenceLikeCpp::Talent => TALENT_SQL,
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SummonProperties => SUMMON_PROPERTIES_SQL,
        SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies => BATTLE_PET_SPECIES_SQL,
    }
}

fn hotfix_table_name_like_cpp(
    table: SpellAcquisitionHotfixTablePersistenceLikeCpp,
) -> &'static str {
    match table {
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellEffect => "spell_effect",
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLearnSpell => "spell_learn_spell",
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc => "spell_misc",
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLevels => "spell_levels",
        SpellAcquisitionHotfixTablePersistenceLikeCpp::Talent => "talent",
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SummonProperties => "summon_properties",
        SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies => "battle_pet_species",
    }
}

fn decode_hotfix_row_like_cpp(
    table: SpellAcquisitionHotfixTablePersistenceLikeCpp,
    row: &[NativeFieldLikeCpp],
) -> Result<SpellAcquisitionHotfixPersistenceRowLikeCpp> {
    match table {
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellEffect => {
            Ok(SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellEffect(
                SpellEffectHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "spell_effect.ID")?,
                    difficulty_id: row.get_nullable_like_cpp(1, "spell_effect.DifficultyID")?,
                    effect_index: row.get_nullable_like_cpp(2, "spell_effect.EffectIndex")?,
                    effect: row.get_nullable_like_cpp(3, "spell_effect.Effect")?,
                    effect_base_points: row
                        .get_nullable_like_cpp(4, "spell_effect.EffectBasePoints")?,
                    effect_die_sides: row
                        .get_nullable_like_cpp(5, "spell_effect.EffectDieSides")?,
                    effect_trigger_spell: row
                        .get_nullable_like_cpp(6, "spell_effect.EffectTriggerSpell")?,
                    effect_misc_value: [
                        row.get_nullable_like_cpp(7, "spell_effect.EffectMiscValue1")?,
                        row.get_nullable_like_cpp(8, "spell_effect.EffectMiscValue2")?,
                    ],
                    implicit_target: [
                        row.get_nullable_like_cpp(9, "spell_effect.ImplicitTarget1")?,
                        row.get_nullable_like_cpp(10, "spell_effect.ImplicitTarget2")?,
                    ],
                    coefficient_bits: f32_bits_like_cpp(row, 11, "spell_effect.Coefficient")?,
                    variance_bits: f32_bits_like_cpp(row, 12, "spell_effect.Variance")?,
                    spell_id: row.get_nullable_like_cpp(13, "spell_effect.SpellID")?,
                    effect_chain_targets: row
                        .get_nullable_like_cpp(14, "spell_effect.EffectChainTargets")?,
                    effect_points_per_resource_bits: f32_bits_like_cpp(
                        row,
                        15,
                        "spell_effect.EffectPointsPerResource",
                    )?,
                    effect_real_points_per_level_bits: f32_bits_like_cpp(
                        row,
                        16,
                        "spell_effect.EffectRealPointsPerLevel",
                    )?,
                    effect_item_type: row
                        .get_nullable_like_cpp(17, "spell_effect.EffectItemType")?,
                    effect_aura: row.get_nullable_like_cpp(18, "spell_effect.EffectAura")?,
                    effect_mechanic: row
                        .get_nullable_like_cpp(19, "spell_effect.EffectMechanic")?,
                    effect_attributes: row
                        .get_nullable_like_cpp(20, "spell_effect.EffectAttributes")?,
                },
            ))
        }
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLearnSpell => Ok(
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellLearnSpell(
                SpellLearnSpellHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "spell_learn_spell.ID")?,
                    spell_id: row.get_nullable_like_cpp(1, "spell_learn_spell.SpellID")?,
                    learn_spell_id: row
                        .get_nullable_like_cpp(2, "spell_learn_spell.LearnSpellID")?,
                    overrides_spell_id: row
                        .get_nullable_like_cpp(3, "spell_learn_spell.OverridesSpellID")?,
                },
            ),
        ),
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc => {
            Ok(SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellMisc(
                SpellMiscHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "spell_misc.ID")?,
                    attributes: [
                        row.get_nullable_like_cpp(1, "spell_misc.Attributes1")?,
                        row.get_nullable_like_cpp(2, "spell_misc.Attributes2")?,
                    ],
                    difficulty_id: row.get_nullable_like_cpp(3, "spell_misc.DifficultyID")?,
                    show_future_spell_player_condition_id: row
                        .get_nullable_like_cpp(4, "spell_misc.ShowFutureSpellPlayerConditionID")?,
                    spell_id: row.get_nullable_like_cpp(5, "spell_misc.SpellID")?,
                },
            ))
        }
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLevels => {
            Ok(SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellLevels(
                SpellLevelsHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "spell_levels.ID")?,
                    difficulty_id: row.get_nullable_like_cpp(1, "spell_levels.DifficultyID")?,
                    base_level: row.get_nullable_like_cpp(2, "spell_levels.BaseLevel")?,
                    spell_level: row.get_nullable_like_cpp(3, "spell_levels.SpellLevel")?,
                    spell_id: row.get_nullable_like_cpp(4, "spell_levels.SpellID")?,
                },
            ))
        }
        SpellAcquisitionHotfixTablePersistenceLikeCpp::Talent => {
            let mut spell_rank = [None; 9];
            for (index, rank) in spell_rank.iter_mut().enumerate() {
                *rank = row
                    .get_nullable_like_cpp(1 + index, &format!("talent.SpellRank{}", index + 1))?;
            }
            Ok(SpellAcquisitionHotfixPersistenceRowLikeCpp::Talent(
                TalentHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "talent.ID")?,
                    spell_rank,
                },
            ))
        }
        SpellAcquisitionHotfixTablePersistenceLikeCpp::SummonProperties => Ok(
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SummonProperties(
                SummonPropertiesHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "summon_properties.ID")?,
                    slot: row.get_nullable_like_cpp(1, "summon_properties.Slot")?,
                    flags_1: row.get_nullable_like_cpp(2, "summon_properties.Flags1")?,
                },
            ),
        ),
        SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies => Ok(
            SpellAcquisitionHotfixPersistenceRowLikeCpp::BattlePetSpecies(
                BattlePetSpeciesHotfixPersistenceRowLikeCpp {
                    record_id: row.get_nullable_like_cpp(0, "battle_pet_species.ID")?,
                    creature_id: row.get_nullable_like_cpp(1, "battle_pet_species.CreatureID")?,
                },
            ),
        ),
    }
}

fn map_spell_reagents_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<SpellReagentsPersistenceRowLikeCpp> {
    Ok(SpellReagentsPersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "spell_reagents.ID")?,
        spell_id: row.get_like_cpp(1, "spell_reagents.SpellID")?,
        reagent: numeric_array_like_cpp(row, 2, "spell_reagents.Reagent")?,
        reagent_count: numeric_array_like_cpp(row, 10, "spell_reagents.ReagentCount")?,
    })
}

fn map_spell_reagents_currency_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<SpellReagentsCurrencyPersistenceRowLikeCpp> {
    Ok(SpellReagentsCurrencyPersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "spell_reagents_currency.ID")?,
        spell_id: row.get_like_cpp(1, "spell_reagents_currency.SpellID")?,
        currency_types_id: row.get_like_cpp(2, "spell_reagents_currency.CurrencyTypesID")?,
        currency_count: row.get_like_cpp(3, "spell_reagents_currency.CurrencyCount")?,
    })
}

fn map_spell_custom_attr_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<SpellCustomAttributePersistenceRowLikeCpp> {
    Ok(SpellCustomAttributePersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_custom_attr.entry")?,
        attributes: row.get_like_cpp(1, "spell_custom_attr.attributes")?,
    })
}

fn map_spell_learn_spell_world_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<SpellLearnSpellWorldPersistenceRowLikeCpp> {
    Ok(SpellLearnSpellWorldPersistenceRowLikeCpp {
        entry: row.get_like_cpp(0, "spell_learn_spell.entry")?,
        spell_id: row.get_like_cpp(1, "spell_learn_spell.SpellID")?,
        active: row.get_like_cpp::<u8>(2, "spell_learn_spell.Active")? != 0,
    })
}

async fn load_hotfix_overlay_like_cpp(
    db: &HotfixDatabase,
    table: SpellAcquisitionHotfixTablePersistenceLikeCpp,
    official: bool,
) -> Result<Vec<SpellAcquisitionHotfixPersistenceRowLikeCpp>> {
    let mut statement = db.prepare(HotfixStatements::base(hotfix_sql_like_cpp(table)));
    statement.set_bool(0, official);
    let result = db.query(&statement).await?;
    collect_rows_like_cpp(result, hotfix_table_name_like_cpp(table), |row| {
        decode_hotfix_row_like_cpp(table, row)
    })
}

async fn query_world_rows_like_cpp<T>(
    db: &WorldDatabase,
    statement: WorldStatements,
    table: &str,
    decode: impl FnMut(&[NativeFieldLikeCpp]) -> Result<T>,
) -> Result<Vec<T>> {
    let result = db.query(&db.prepare(statement)).await?;
    collect_rows_like_cpp(result, table, decode)
}

async fn load_spell_reagents_like_cpp(
    db: &HotfixDatabase,
    official: bool,
) -> Result<Vec<SpellReagentsPersistenceRowLikeCpp>> {
    let mut statement = db.prepare(HotfixStatements::base(SPELL_REAGENTS_SQL));
    statement.set_bool(0, official);
    let result = db.query(&statement).await?;
    collect_rows_like_cpp(result, "spell_reagents", map_spell_reagents_row_like_cpp)
}

async fn load_spell_reagents_currency_like_cpp(
    db: &HotfixDatabase,
    official: bool,
) -> Result<Vec<SpellReagentsCurrencyPersistenceRowLikeCpp>> {
    let mut statement = db.prepare(HotfixStatements::base(SPELL_REAGENTS_CURRENCY_SQL));
    statement.set_bool(0, official);
    let result = db.query(&statement).await?;
    collect_rows_like_cpp(
        result,
        "spell_reagents_currency",
        map_spell_reagents_currency_row_like_cpp,
    )
}

fn classify_like_cpp<T>(result: Result<T>) -> SpellAcquisitionStartupLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => SpellAcquisitionStartupLoadOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

fn classify_checked<T>(result: Result<T>) -> SpellAcquisitionStartupLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => SpellAcquisitionStartupLoadOutcomeLikeCpp::Failed {
            reason: format!("{error:#}"),
        },
    }
}

pub struct MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp {
    hotfix_db: Arc<HotfixDatabase>,
    world_db: Arc<WorldDatabase>,
}

impl MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp {
    pub fn new(hotfix_db: Arc<HotfixDatabase>, world_db: Arc<WorldDatabase>) -> Self {
        Self {
            hotfix_db,
            world_db,
        }
    }
}

impl SpellAcquisitionStartupPersistencePortLikeCpp
    for MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp
{
    fn load_hotfix_overlay_like_cpp(
        &self,
        table: SpellAcquisitionHotfixTablePersistenceLikeCpp,
        official: bool,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<SpellAcquisitionHotfixPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(load_hotfix_overlay_like_cpp(&self.hotfix_db, table, official).await)
        })
    }
    fn load_serverside_spell_effects_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<ServersideSpellEffectPersistenceRowLikeCpp>>,
    > {
        Box::pin(
            async move { classify_checked(checked_rows::serverside_effects(&self.world_db).await) },
        )
    }
    fn load_serverside_spells_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<ServersideSpellPersistenceRowLikeCpp>>,
    > {
        Box::pin(
            async move { classify_checked(checked_rows::serverside_spells(&self.world_db).await) },
        )
    }
    fn load_spell_custom_attributes_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<SpellCustomAttributePersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(
                query_world_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_SPELL_CUSTOM_ATTR,
                    "spell_custom_attr",
                    map_spell_custom_attr_row_like_cpp,
                )
                .await,
            )
        })
    }
    fn load_spell_learn_spells_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<SpellLearnSpellWorldPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(
                query_world_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_SPELL_LEARN_SPELL,
                    "spell_learn_spell",
                    map_spell_learn_spell_world_row_like_cpp,
                )
                .await,
            )
        })
    }
    fn load_trainer_spell_audit_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<TrainerSpellAuditPersistenceCatalogLikeCpp>,
    > {
        Box::pin(async move {
            let result = async {
                let script_binding_ids = query_world_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_TRAINER_CAST_SCRIPT_BINDING_IDS,
                    "spell_script_names",
                    |row| row.get_nullable_like_cpp::<i32>(0, "spell_script_names.spell_id"),
                )
                .await?
                .into_iter()
                .flatten()
                .collect();
                let legacy_script_ids = query_world_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_TRAINER_CAST_LEGACY_SCRIPT_IDS,
                    "spell_scripts",
                    |row| row.get_nullable_like_cpp::<u32>(0, "spell_scripts.id"),
                )
                .await?
                .into_iter()
                .flatten()
                .collect();
                let condition_spell_ids = query_world_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_TRAINER_CAST_CONDITION_IDS,
                    "conditions",
                    |row| row.get_nullable_like_cpp::<i32>(0, "conditions.SourceEntry"),
                )
                .await?
                .into_iter()
                .flatten()
                .collect();
                Ok(TrainerSpellAuditPersistenceCatalogLikeCpp {
                    script_binding_ids,
                    legacy_script_ids,
                    condition_spell_ids,
                })
            }
            .await;
            classify_like_cpp(result)
        })
    }
    fn load_spell_reagents_overlay_like_cpp(
        &self,
        official: bool,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<SpellReagentsPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(load_spell_reagents_like_cpp(&self.hotfix_db, official).await)
        })
    }

    fn load_spell_reagents_currency_overlay_like_cpp(
        &self,
        official: bool,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellAcquisitionStartupLoadOutcomeLikeCpp<Vec<SpellReagentsCurrencyPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(
                load_spell_reagents_currency_like_cpp(&self.hotfix_db, official).await,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatementDef;

    #[test]
    fn acquisition_source_manifests_are_complete() {
        let tables = [
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellEffect,
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLearnSpell,
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc,
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLevels,
            SpellAcquisitionHotfixTablePersistenceLikeCpp::Talent,
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SummonProperties,
            SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies,
        ];
        assert!(
            tables
                .into_iter()
                .all(|table| hotfix_sql_like_cpp(table).contains("VerifiedBuild"))
        );
        let statements = [
            WorldStatements::SEL_SERVERSIDE_SPELL_EFFECT,
            WorldStatements::SEL_SERVERSIDE_SPELL,
            WorldStatements::SEL_SPELL_CUSTOM_ATTR,
            WorldStatements::SEL_SPELL_LEARN_SPELL,
            WorldStatements::SEL_TRAINER_CAST_SCRIPT_BINDING_IDS,
            WorldStatements::SEL_TRAINER_CAST_LEGACY_SCRIPT_IDS,
            WorldStatements::SEL_TRAINER_CAST_CONDITION_IDS,
        ];
        assert!(
            statements
                .into_iter()
                .all(|statement| !statement.sql().is_empty())
        );

        let projection = SPELL_EFFECT_SQL
            .strip_prefix("SELECT ")
            .and_then(|sql| sql.split_once(" FROM spell_effect "))
            .map(|(columns, _)| columns.split(", ").collect::<Vec<_>>())
            .expect("SpellEffect SQL projection");
        assert_eq!(projection.len(), 21);
        assert_eq!(
            &projection[14..=20],
            &[
                "EffectChainTargets",
                "EffectPointsPerResource",
                "EffectRealPointsPerLevel",
                "EffectItemType",
                "EffectAura",
                "EffectMechanic",
                "EffectAttributes",
            ]
        );
        assert_eq!(
            SPELL_REAGENTS_SQL,
            concat!(
                "SELECT ID, SpellID, Reagent1, Reagent2, Reagent3, Reagent4, ",
                "Reagent5, Reagent6, Reagent7, Reagent8, ReagentCount1, ReagentCount2, ",
                "ReagentCount3, ReagentCount4, ReagentCount5, ReagentCount6, ",
                "ReagentCount7, ReagentCount8 FROM spell_reagents ",
                "WHERE (`VerifiedBuild` > 0) = ?"
            )
        );
    }

    #[test]
    fn acquisition_row_mappers_decode_schema_widths_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        let custom =
            map_spell_custom_attr_row_like_cpp(&[Native::UInt32(100), Native::UInt32(0x8000_0001)])
                .unwrap();
        assert_eq!(custom.spell_id, 100);
        assert_eq!(custom.attributes, 0x8000_0001);
        assert!(
            map_spell_custom_attr_row_like_cpp(&[
                Native::Unsupported("NEWDECIMAL".into()),
                Native::UInt32(0),
            ])
            .is_err()
        );

        let learn = map_spell_learn_spell_world_row_like_cpp(&[
            Native::UInt32(200),
            Native::UInt32(201),
            Native::UInt8(1),
        ])
        .unwrap();
        assert!(learn.active);

        let currency = map_spell_reagents_currency_row_like_cpp(&[
            Native::UInt32(1),
            Native::UInt32(300),
            Native::UInt16(10),
            Native::UInt16(5),
        ])
        .unwrap();
        assert_eq!(currency.currency_count, 5);
        assert!(
            map_spell_reagents_currency_row_like_cpp(&[
                Native::UInt32(1),
                Native::UInt32(300),
                Native::UInt32(70_000),
                Native::UInt16(5),
            ])
            .is_err()
        );

        let misc = decode_hotfix_row_like_cpp(
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc,
            &[
                Native::UInt32(5),
                Native::UInt32(0x8000_0000),
                Native::Int32(-2),
                Native::UInt8(0),
                Native::Int32(12),
                Native::Int32(133),
            ],
        )
        .unwrap();
        assert!(matches!(
            misc,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellMisc(row)
                if row.attributes == [Some(0x8000_0000), Some(-2)] && row.spell_id == Some(133)
        ));
        assert!(
            decode_hotfix_row_like_cpp(
                SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies,
                &[Native::Text("bad".into()), Native::Int32(1)],
            )
            .is_err()
        );
    }
}
