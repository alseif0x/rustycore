//! MariaDB adapter for C++ `SpellMgr` World catalogs.

use std::sync::Arc;

use anyhow::Result as AnyResult;

use wow_persistence::{
    PersistenceFutureLikeCpp, SpellAreaPersistenceRowLikeCpp, SpellGroupPersistenceRowLikeCpp,
    SpellGroupStackRulePersistenceRowLikeCpp, SpellLinkedPersistenceRowLikeCpp,
    SpellPetAuraPersistenceRowLikeCpp, SpellProcPersistenceRowLikeCpp,
    SpellRequiredPersistenceRowLikeCpp, SpellScriptNamePersistenceRowLikeCpp,
    SpellTargetPositionPersistenceRowLikeCpp, SpellThreatPersistenceRowLikeCpp,
    SpellTotemModelPersistenceRowLikeCpp, SpellWorldCatalogLoadOutcomeLikeCpp,
    SpellWorldCatalogPersistencePortLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{WorldDatabase, WorldStatements};

const SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP: [WorldStatements; 11] = [
    WorldStatements::SEL_SPELL_AREA,
    WorldStatements::SEL_SPELL_TARGET_POSITION,
    WorldStatements::SEL_SPELL_PROC,
    WorldStatements::SEL_SPELL_REQUIRED,
    WorldStatements::SEL_SPELL_GROUP,
    WorldStatements::SEL_SPELL_GROUP_STACK_RULES,
    WorldStatements::SEL_SPELL_THREATS,
    WorldStatements::SEL_SPELL_LINKED,
    WorldStatements::SEL_SPELL_TOTEM_MODEL,
    WorldStatements::SEL_SPELL_PET_AURAS,
    WorldStatements::SEL_SPELL_SCRIPT_NAMES,
];

async fn query_checked_rows_like_cpp<T>(
    db: &WorldDatabase,
    statement: WorldStatements,
    table: &str,
    decode: impl FnMut(&[NativeFieldLikeCpp]) -> AnyResult<T>,
) -> AnyResult<Vec<T>> {
    let result = db.query(&db.prepare(statement)).await?;
    collect_rows_like_cpp(result, table, decode)
}

fn required_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> AnyResult<SpellRequiredPersistenceRowLikeCpp> {
    Ok(SpellRequiredPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_required.spell_id")?,
        req_spell: row.get_like_cpp(1, "spell_required.req_spell")?,
    })
}

fn threat_row_like_cpp(row: &[NativeFieldLikeCpp]) -> AnyResult<SpellThreatPersistenceRowLikeCpp> {
    Ok(SpellThreatPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_threat.entry")?,
        flat_mod: row.get_like_cpp(1, "spell_threat.flatMod")?,
        pct_mod: row.get_like_cpp(2, "spell_threat.pctMod")?,
        ap_pct_mod: row.get_like_cpp(3, "spell_threat.apPctMod")?,
    })
}

fn linked_row_like_cpp(row: &[NativeFieldLikeCpp]) -> AnyResult<SpellLinkedPersistenceRowLikeCpp> {
    Ok(SpellLinkedPersistenceRowLikeCpp {
        spell_trigger: row.get_like_cpp(0, "spell_linked_spell.spell_trigger")?,
        spell_effect: row.get_like_cpp(1, "spell_linked_spell.spell_effect")?,
        link_type: row.get_like_cpp(2, "spell_linked_spell.type")?,
    })
}

fn totem_model_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> AnyResult<SpellTotemModelPersistenceRowLikeCpp> {
    Ok(SpellTotemModelPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_totem_model.SpellID")?,
        race_id: row.get_like_cpp(1, "spell_totem_model.RaceID")?,
        display_id: row.get_like_cpp(2, "spell_totem_model.DisplayID")?,
    })
}

fn pet_aura_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> AnyResult<SpellPetAuraPersistenceRowLikeCpp> {
    Ok(SpellPetAuraPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_pet_auras.spell")?,
        effect_index: row.get_like_cpp(1, "spell_pet_auras.effectId")?,
        pet_entry: row.get_like_cpp(2, "spell_pet_auras.pet")?,
        aura_id: row.get_like_cpp(3, "spell_pet_auras.aura")?,
    })
}

fn area_row_like_cpp(row: &[NativeFieldLikeCpp]) -> AnyResult<SpellAreaPersistenceRowLikeCpp> {
    Ok(SpellAreaPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_area.spell")?,
        area_id: row.get_like_cpp(1, "spell_area.area")?,
        quest_start: row.get_like_cpp(2, "spell_area.quest_start")?,
        quest_start_status: row.get_like_cpp(3, "spell_area.quest_start_status")?,
        quest_end_status: row.get_like_cpp(4, "spell_area.quest_end_status")?,
        quest_end: row.get_like_cpp(5, "spell_area.quest_end")?,
        aura_spell: row.get_like_cpp(6, "spell_area.aura_spell")?,
        race_mask: row.get_like_cpp(7, "spell_area.racemask")?,
        gender: row.get_like_cpp(8, "spell_area.gender")?,
        flags: row.get_like_cpp(9, "spell_area.flags")?,
    })
}

fn group_row_like_cpp(row: &[NativeFieldLikeCpp]) -> AnyResult<SpellGroupPersistenceRowLikeCpp> {
    Ok(SpellGroupPersistenceRowLikeCpp {
        group_id: row.get_like_cpp(0, "spell_group.id")?,
        spell_id: row.get_like_cpp(1, "spell_group.spell_id")?,
    })
}

fn group_stack_rule_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> AnyResult<SpellGroupStackRulePersistenceRowLikeCpp> {
    Ok(SpellGroupStackRulePersistenceRowLikeCpp {
        group_id: row.get_like_cpp(0, "spell_group_stack_rules.group_id")?,
        stack_rule: row.get_like_cpp(1, "spell_group_stack_rules.stack_rule")?,
    })
}

fn target_position_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> AnyResult<SpellTargetPositionPersistenceRowLikeCpp> {
    let effect_index: u8 = row.get_like_cpp(1, "spell_target_position.EffectIndex")?;
    Ok(SpellTargetPositionPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_target_position.ID")?,
        effect_index: u32::from(effect_index),
        target_map_id: row.get_like_cpp(2, "spell_target_position.MapID")?,
        x: row.get_like_cpp(3, "spell_target_position.PositionX")?,
        y: row.get_like_cpp(4, "spell_target_position.PositionY")?,
        z: row.get_like_cpp(5, "spell_target_position.PositionZ")?,
        orientation: row.get_nullable_like_cpp(6, "spell_target_position.Orientation")?,
    })
}

fn proc_row_like_cpp(row: &[NativeFieldLikeCpp]) -> AnyResult<SpellProcPersistenceRowLikeCpp> {
    Ok(SpellProcPersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_proc.SpellID")?,
        school_mask: row.get_like_cpp(1, "spell_proc.SchoolMask")?,
        spell_family_name: row.get_like_cpp(2, "spell_proc.SpellFamilyName")?,
        spell_family_mask: [
            row.get_like_cpp(3, "spell_proc.SpellFamilyMask1")?,
            row.get_like_cpp(4, "spell_proc.SpellFamilyMask2")?,
            row.get_like_cpp(5, "spell_proc.SpellFamilyMask3")?,
            row.get_like_cpp(6, "spell_proc.SpellFamilyMask4")?,
        ],
        proc_flags: [
            row.get_like_cpp(7, "spell_proc.ProcFlags")?,
            row.get_like_cpp(8, "spell_proc.ProcFlags2")?,
        ],
        spell_type_mask: row.get_like_cpp(9, "spell_proc.SpellTypeMask")?,
        spell_phase_mask: row.get_like_cpp(10, "spell_proc.SpellPhaseMask")?,
        hit_mask: row.get_like_cpp(11, "spell_proc.HitMask")?,
        attributes_mask: row.get_like_cpp(12, "spell_proc.AttributesMask")?,
        disable_effects_mask: row.get_like_cpp(13, "spell_proc.DisableEffectsMask")?,
        procs_per_minute: row.get_like_cpp(14, "spell_proc.ProcsPerMinute")?,
        chance: row.get_like_cpp(15, "spell_proc.Chance")?,
        cooldown_ms: row.get_like_cpp(16, "spell_proc.Cooldown")?,
        charges: row.get_like_cpp(17, "spell_proc.Charges")?,
    })
}

fn script_name_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> AnyResult<SpellScriptNamePersistenceRowLikeCpp> {
    Ok(SpellScriptNamePersistenceRowLikeCpp {
        spell_id: row.get_like_cpp(0, "spell_script_names.spell_id")?,
        script_name: row.get_string_like_cpp(1, "spell_script_names.ScriptName")?,
    })
}

fn classify_checked_rows<T>(result: AnyResult<Vec<T>>) -> SpellWorldCatalogLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => SpellWorldCatalogLoadOutcomeLikeCpp::Failed {
            reason: format!("{error:#}"),
        },
    }
}

pub struct MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
}

impl MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self { world_db }
    }
}

impl SpellWorldCatalogPersistencePortLikeCpp for MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp {
    fn load_spell_area_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellAreaPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[0],
                    "spell_area",
                    area_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_target_position_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellTargetPositionPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[1],
                    "spell_target_position",
                    target_position_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_proc_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellProcPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[2],
                    "spell_proc",
                    proc_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_required_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellRequiredPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[3],
                    "spell_required",
                    required_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_group_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellGroupPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[4],
                    "spell_group",
                    group_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_group_stack_rule_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellGroupStackRulePersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[5],
                    "spell_group_stack_rules",
                    group_stack_rule_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_threat_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellThreatPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[6],
                    "spell_threat",
                    threat_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_linked_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellLinkedPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[7],
                    "spell_linked_spell",
                    linked_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_totem_model_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellTotemModelPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[8],
                    "spell_totem_model",
                    totem_model_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_pet_aura_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellPetAuraPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[9],
                    "spell_pet_auras",
                    pet_aura_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_spell_script_name_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        SpellWorldCatalogLoadOutcomeLikeCpp<SpellScriptNamePersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_checked_rows(
                query_checked_rows_like_cpp(
                    &self.world_db,
                    SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP[10],
                    "spell_script_names",
                    script_name_row_like_cpp,
                )
                .await,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatementDef;
    use wow_persistence::SpellWorldCatalogLoadOutcomeLikeCpp;

    #[test]
    fn spell_world_catalog_statement_manifest_matches_cpp_queries() {
        assert_eq!(
            SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP,
            [
                WorldStatements::SEL_SPELL_AREA,
                WorldStatements::SEL_SPELL_TARGET_POSITION,
                WorldStatements::SEL_SPELL_PROC,
                WorldStatements::SEL_SPELL_REQUIRED,
                WorldStatements::SEL_SPELL_GROUP,
                WorldStatements::SEL_SPELL_GROUP_STACK_RULES,
                WorldStatements::SEL_SPELL_THREATS,
                WorldStatements::SEL_SPELL_LINKED,
                WorldStatements::SEL_SPELL_TOTEM_MODEL,
                WorldStatements::SEL_SPELL_PET_AURAS,
                WorldStatements::SEL_SPELL_SCRIPT_NAMES,
            ]
        );
        assert_eq!(
            SPELL_WORLD_CATALOG_STATEMENTS_LIKE_CPP.map(WorldStatements::sql),
            [
                "SELECT spell, area, quest_start, quest_start_status, quest_end_status, quest_end, aura_spell, racemask, gender, flags FROM spell_area",
                "SELECT ID, EffectIndex, MapID, PositionX, PositionY, PositionZ, Orientation FROM spell_target_position",
                "SELECT SpellId, SchoolMask, SpellFamilyName, SpellFamilyMask0, SpellFamilyMask1, SpellFamilyMask2, SpellFamilyMask3, ProcFlags, ProcFlags2, SpellTypeMask, SpellPhaseMask, HitMask, AttributesMask, DisableEffectsMask, ProcsPerMinute, Chance, Cooldown, Charges FROM spell_proc",
                "SELECT spell_id, req_spell from spell_required",
                "SELECT id, spell_id FROM spell_group",
                "SELECT group_id, stack_rule FROM spell_group_stack_rules",
                "SELECT entry, flatMod, pctMod, apPctMod FROM spell_threat",
                "SELECT spell_trigger, spell_effect, type FROM spell_linked_spell",
                "SELECT SpellID, RaceID, DisplayID from spell_totem_model",
                "SELECT spell, effectId, pet, aura FROM spell_pet_auras",
                "SELECT spell_id, ScriptName FROM spell_script_names",
            ]
        );
    }

    #[test]
    fn successful_empty_query_keeps_loaded_classification() {
        assert_eq!(
            classify_checked_rows::<u8>(Ok(Vec::new())),
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(Vec::new())
        );
    }

    #[test]
    fn every_statement_column_maps_to_the_typed_contract_and_fails_closed() {
        use NativeFieldLikeCpp as Native;

        assert_eq!(
            area_row_like_cpp(&[
                Native::UInt32(1),
                Native::UInt32(2),
                Native::UInt32(3),
                Native::Int32(4),
                Native::Int32(5),
                Native::UInt32(6),
                Native::Int32(-7),
                Native::UInt64(8),
                Native::UInt8(2),
                Native::UInt8(9),
            ])
            .unwrap(),
            SpellAreaPersistenceRowLikeCpp {
                spell_id: 1,
                area_id: 2,
                quest_start: 3,
                quest_start_status: 4,
                quest_end_status: 5,
                quest_end: 6,
                aura_spell: -7,
                race_mask: 8,
                gender: 2,
                flags: 9,
            }
        );
        assert_eq!(
            required_row_like_cpp(&[Native::Int32(1), Native::Int32(2)]).unwrap(),
            SpellRequiredPersistenceRowLikeCpp {
                spell_id: 1,
                req_spell: 2,
            }
        );
        assert_eq!(
            threat_row_like_cpp(&[
                Native::UInt32(3),
                Native::Int32(-4),
                Native::Float(5.5),
                Native::Float(6.5),
            ])
            .unwrap(),
            SpellThreatPersistenceRowLikeCpp {
                spell_id: 3,
                flat_mod: -4,
                pct_mod: 5.5,
                ap_pct_mod: 6.5,
            }
        );
        assert_eq!(
            linked_row_like_cpp(&[Native::Int32(-7), Native::Int32(8), Native::UInt8(2)]).unwrap(),
            SpellLinkedPersistenceRowLikeCpp {
                spell_trigger: -7,
                spell_effect: 8,
                link_type: 2,
            }
        );
        assert_eq!(
            totem_model_row_like_cpp(&[Native::UInt32(9), Native::UInt8(10), Native::UInt32(11)])
                .unwrap(),
            SpellTotemModelPersistenceRowLikeCpp {
                spell_id: 9,
                race_id: 10,
                display_id: 11,
            }
        );
        assert_eq!(
            pet_aura_row_like_cpp(&[
                Native::UInt32(12),
                Native::UInt8(13),
                Native::UInt32(14),
                Native::UInt32(15),
            ])
            .unwrap(),
            SpellPetAuraPersistenceRowLikeCpp {
                spell_id: 12,
                effect_index: 13,
                pet_entry: 14,
                aura_id: 15,
            }
        );
        assert_eq!(
            group_row_like_cpp(&[Native::UInt32(16), Native::Int32(-17)]).unwrap(),
            SpellGroupPersistenceRowLikeCpp {
                group_id: 16,
                spell_id: -17,
            }
        );
        assert_eq!(
            group_stack_rule_row_like_cpp(&[Native::UInt32(18), Native::Int8(3)]).unwrap(),
            SpellGroupStackRulePersistenceRowLikeCpp {
                group_id: 18,
                stack_rule: 3,
            }
        );
        assert_eq!(
            target_position_row_like_cpp(&[
                Native::UInt32(19),
                Native::UInt8(2),
                Native::UInt16(20),
                Native::Float(1.0),
                Native::Float(2.0),
                Native::Float(3.0),
                Native::Float(4.0),
            ])
            .unwrap(),
            SpellTargetPositionPersistenceRowLikeCpp {
                spell_id: 19,
                effect_index: 2,
                target_map_id: 20,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                orientation: Some(4.0),
            }
        );
        assert!(
            target_position_row_like_cpp(&[
                Native::UInt32(19),
                Native::UInt16(300),
                Native::UInt16(20),
                Native::Float(1.0),
                Native::Float(2.0),
                Native::Float(3.0),
                Native::Null,
            ])
            .is_err()
        );
        assert_eq!(
            script_name_row_like_cpp(&[
                Native::Int32(-116),
                Native::Text("spell_mage_frostbolt".to_string()),
            ])
            .unwrap(),
            SpellScriptNamePersistenceRowLikeCpp {
                spell_id: -116,
                script_name: "spell_mage_frostbolt".to_string(),
            }
        );
        assert_eq!(
            script_name_row_like_cpp(&[Native::Int32(42), Native::Null]).unwrap(),
            SpellScriptNamePersistenceRowLikeCpp {
                spell_id: 42,
                script_name: String::new(),
            }
        );
        assert!(script_name_row_like_cpp(&[Native::Int32(42), Native::UInt32(7)]).is_err());
        assert!(
            script_name_row_like_cpp(&[
                Native::UInt64(u64::from(u32::MAX)),
                Native::Text("spell_x".to_string()),
            ])
            .is_err()
        );
    }

    #[test]
    fn proc_row_uses_exact_widths_and_preserves_full_payloads() {
        let mut fields = vec![NativeFieldLikeCpp::UInt32(0); 18];
        fields[0] = NativeFieldLikeCpp::Int32(-1);
        fields[1] = NativeFieldLikeCpp::UInt8(u8::MAX);
        fields[2] = NativeFieldLikeCpp::UInt16(u16::MAX);
        fields[3] = NativeFieldLikeCpp::UInt32(u32::MAX);
        fields[4] = NativeFieldLikeCpp::UInt32(0x8000_0000);
        fields[5] = NativeFieldLikeCpp::UInt32(0x1234_5678);
        fields[6] = NativeFieldLikeCpp::UInt32(0xABCD_EF01);
        fields[7] = NativeFieldLikeCpp::UInt32(u32::MAX);
        fields[8] = NativeFieldLikeCpp::UInt32(0x8000_0000);
        fields[14] = NativeFieldLikeCpp::Float(1.25);
        fields[15] = NativeFieldLikeCpp::Float(0.125);
        fields[16] = NativeFieldLikeCpp::UInt32(u32::MAX);
        fields[17] = NativeFieldLikeCpp::UInt8(u8::MAX);

        let decoded = proc_row_like_cpp(&fields).unwrap();
        assert_eq!(decoded.spell_id, -1);
        assert_eq!(decoded.school_mask, u8::MAX);
        assert_eq!(decoded.spell_family_name, u16::MAX);
        assert_eq!(
            decoded.spell_family_mask,
            [u32::MAX, 0x8000_0000, 0x1234_5678, 0xABCD_EF01]
        );
        assert_eq!(decoded.proc_flags, [u32::MAX, 0x8000_0000]);
        assert_eq!(decoded.procs_per_minute, 1.25);
        assert_eq!(decoded.chance, 0.125);
        assert_eq!(decoded.cooldown_ms, u32::MAX);
        assert_eq!(decoded.charges, u8::MAX);

        let null = proc_row_like_cpp(&vec![NativeFieldLikeCpp::Null; 18]).unwrap();
        assert_eq!(null.spell_id, 0);
        assert_eq!(null.spell_family_mask, [0; 4]);
        assert_eq!(null.procs_per_minute, 0.0);
        assert_eq!(null.charges, 0);

        fields[2] = NativeFieldLikeCpp::UInt32(65_536);
        assert!(proc_row_like_cpp(&fields).is_err());
        fields[2] = NativeFieldLikeCpp::UInt16(0);
        fields[17] = NativeFieldLikeCpp::UInt16(256);
        assert!(proc_row_like_cpp(&fields).is_err());
        fields[17] = NativeFieldLikeCpp::UInt8(0);
        fields[0] = NativeFieldLikeCpp::UInt64(u64::from(u32::MAX));
        assert!(proc_row_like_cpp(&fields).is_err());
    }
}
