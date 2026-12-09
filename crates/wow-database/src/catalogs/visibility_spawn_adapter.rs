//! MariaDB adapter for transitional visibility spawn reads.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    CreatureVisibilityPersistenceRowLikeCpp, GameObjectVisibilityPersistenceRowLikeCpp,
    PersistenceFutureLikeCpp, VisibilitySpawnCatalogOutcomeLikeCpp,
    VisibilitySpawnCatalogPersistencePortLikeCpp, VisibilitySpawnCatalogRequestLikeCpp,
};

use crate::field_like_cpp::{FieldNumberLikeCpp, FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{PreparedStatement, WorldDatabase, WorldStatements};

fn bounds_statement_like_cpp(
    statement: WorldStatements,
    request: VisibilitySpawnCatalogRequestLikeCpp,
) -> PreparedStatement {
    let mut statement = PreparedStatement::for_statement(statement);
    statement.set_u16(0, request.map_id);
    statement.set_f32(1, request.x_min);
    statement.set_f32(2, request.x_max);
    statement.set_f32(3, request.y_min);
    statement.set_f32(4, request.y_max);
    statement
}

fn array_like_cpp<T: FieldNumberLikeCpp, const N: usize>(
    row: &[NativeFieldLikeCpp],
    first_column: usize,
    field: &str,
) -> Result<[T; N]> {
    let mut values = [T::default(); N];
    for (index, value) in values.iter_mut().enumerate() {
        *value = row.get_like_cpp(first_column + index, &format!("{field}{index}"))?;
    }
    Ok(values)
}

fn decode_creature(row: &[NativeFieldLikeCpp]) -> Result<CreatureVisibilityPersistenceRowLikeCpp> {
    let base_attack_time: u32 = row.get_like_cpp(21, "creature_template.BaseAttackTime")?;
    let range_attack_time: u32 = row
        .get_nullable_like_cpp(22, "creature_template.RangeAttackTime")?
        .unwrap_or(base_attack_time);
    let faction: u16 = row.get_like_cpp(11, "creature_template.faction")?;
    Ok(CreatureVisibilityPersistenceRowLikeCpp {
        spawn_guid: row.get_like_cpp(0, "creature.guid")?,
        entry: row.get_like_cpp(1, "creature.id")?,
        position: array_like_cpp(row, 2, "creature.position_")?,
        current_health: row.get_like_cpp(6, "creature.curhealth")?,
        current_mana: row.get_like_cpp(7, "creature.curmana")?,
        model_id: row.get_like_cpp(8, "creature.modelid")?,
        min_level: row
            .get_nullable_like_cpp(9, "creature_template_difficulty.MinLevel")?
            .unwrap_or(1),
        faction: i32::from(faction),
        template_npc_flags: row.get_like_cpp(12, "creature_template.npcflag")?,
        template_unit_flags: array_like_cpp(row, 13, "creature_template.unit_flags")?,
        speed_walk: row.get_like_cpp(16, "creature_template.speed_walk")?,
        speed_run: row.get_like_cpp(17, "creature_template.speed_run")?,
        scale: row.get_like_cpp(18, "creature_template.scale")?,
        unit_class: row.get_like_cpp(19, "creature_template.unit_class")?,
        flags_extra: row.get_like_cpp(20, "creature_template.flags_extra")?,
        attack_time: [base_attack_time, range_attack_time],
        template_display_id: row.get_like_cpp(23, "creature_template_model.CreatureDisplayID")?,
        template_display_scale: row
            .get_nullable_like_cpp(42, "creature_template_model.DisplayScale")?
            .unwrap_or(1.0),
        loot_id: row.get_like_cpp(24, "creature_template_difficulty.LootID")?,
        skin_loot_id: row.get_like_cpp(25, "creature_template_difficulty.SkinLootID")?,
        gold: [
            row.get_like_cpp(26, "creature_template_difficulty.GoldMin")?,
            row.get_like_cpp(27, "creature_template_difficulty.GoldMax")?,
        ],
        phase_use_flags: row.get_like_cpp(28, "creature.phaseUseFlags")?,
        phase_id: row.get_like_cpp(29, "creature.phaseid")?,
        phase_group_id: row.get_like_cpp(30, "creature.phasegroup")?,
        terrain_swap_map: row.get_like_cpp(31, "creature.terrainSwapMap")?,
        ground_movement_type: row
            .get_nullable_like_cpp(32, "creature_movement.Ground")?
            .unwrap_or(1),
        swim_allowed: row
            .get_nullable_like_cpp::<u8>(33, "creature_movement.Swim")?
            .unwrap_or(1)
            != 0,
        flight_movement_type: row
            .get_nullable_like_cpp(34, "creature_movement.Flight")?
            .unwrap_or(0),
        rooted: row
            .get_nullable_like_cpp::<u8>(35, "creature_movement.Rooted")?
            .unwrap_or(0)
            != 0,
        chase_movement_type: row
            .get_nullable_like_cpp(36, "creature_movement.Chase")?
            .unwrap_or(0),
        random_movement_type: row
            .get_nullable_like_cpp(37, "creature_movement.Random")?
            .unwrap_or(0),
        interaction_pause_timer_ms: row
            .get_nullable_like_cpp(38, "creature_movement.InteractionPauseTimer")?
            .unwrap_or(180_000),
        wander_distance: row
            .get_like_cpp::<f32>(39, "creature.wander_distance")?
            .max(0.0),
        effective_movement_type: row.get_like_cpp(40, "creature.MovementType")?,
        waypoint_path_id: row.get_like_cpp(41, "creature_addon.PathId")?,
        classification: row.get_like_cpp(43, "creature_template.Classification")?,
        regen_health: row.get_like_cpp::<u8>(44, "creature_template.RegenHealth")? != 0,
        spawn_npc_flags_override: row.get_nullable_like_cpp(45, "creature.npcflag")?,
        spawn_unit_flags_override: [
            row.get_nullable_like_cpp(46, "creature.unit_flags")?,
            row.get_nullable_like_cpp(47, "creature.unit_flags2")?,
            row.get_nullable_like_cpp(48, "creature.unit_flags3")?,
        ],
        equipment_id: row.get_like_cpp(49, "creature.equipment_id")?,
        respawn_delay_secs: row
            .get_nullable_like_cpp(50, "creature.spawntimesecs")?
            .unwrap_or(300),
        spawn_difficulties: row.get_string_like_cpp(51, "creature.spawnDifficulties")?,
        script_name: row.get_string_like_cpp(52, "creature.ScriptName")?,
        string_id: row
            .get_nullable_string_like_cpp(53, "creature.StringId")?
            .filter(|v| !v.is_empty()),
        vehicle_id: row.get_like_cpp(54, "creature_template.VehicleId")?,
    })
}

fn decode_gameobject(
    row: &[NativeFieldLikeCpp],
) -> Result<GameObjectVisibilityPersistenceRowLikeCpp> {
    Ok(GameObjectVisibilityPersistenceRowLikeCpp {
        spawn_guid: row.get_like_cpp(0, "gameobject.guid")?,
        entry: row.get_like_cpp(1, "gameobject.id")?,
        position: array_like_cpp(row, 2, "gameobject.position_")?,
        rotation: array_like_cpp(row, 6, "gameobject.rotation")?,
        anim_progress: row.get_like_cpp(10, "gameobject.animprogress")?,
        state: row.get_like_cpp(11, "gameobject.state")?,
        go_type: row.get_like_cpp(12, "gameobject_template.type")?,
        display_id: row.get_like_cpp(13, "gameobject_template.displayId")?,
        scale: row.get_like_cpp(15, "gameobject_template.size")?,
        template_data: array_like_cpp(row, 16, "gameobject_template.Data")?,
        phase_use_flags: row.get_like_cpp(51, "gameobject.phaseUseFlags")?,
        phase_id: row.get_like_cpp(52, "gameobject.phaseid")?,
        phase_group_id: row.get_like_cpp(53, "gameobject.phasegroup")?,
        terrain_swap_map: row.get_like_cpp(54, "gameobject.terrainSwapMap")?,
        effective_flags: row.get_like_cpp(55, "gameobject_overrides.flags")?,
        effective_faction: row.get_like_cpp(56, "gameobject_overrides.faction")?,
        override_source_known: row.get_bool_like_cpp(57, "gameobject.override_source_known")?,
        parent_rotation: [
            row.get_like_cpp(58, "gameobject_addon.parent_rotation0")?,
            row.get_like_cpp(59, "gameobject_addon.parent_rotation1")?,
            row.get_like_cpp(60, "gameobject_addon.parent_rotation2")?,
            row.get_nullable_like_cpp(61, "gameobject_addon.parent_rotation3")?
                .unwrap_or(1.0),
        ],
    })
}

pub struct MariaDbVisibilitySpawnCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
}
impl MariaDbVisibilitySpawnCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self { world_db }
    }
}

impl VisibilitySpawnCatalogPersistencePortLikeCpp
    for MariaDbVisibilitySpawnCatalogPersistenceAdapterLikeCpp
{
    fn load_creatures_in_bounds_like_cpp(
        &self,
        request: VisibilitySpawnCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        '_,
        VisibilitySpawnCatalogOutcomeLikeCpp<CreatureVisibilityPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            load_rows(
                &self.world_db,
                bounds_statement_like_cpp(WorldStatements::SEL_CREATURES_IN_RANGE, request),
                "creature_visibility",
                decode_creature,
            )
            .await
        })
    }
    fn load_gameobjects_in_bounds_like_cpp(
        &self,
        request: VisibilitySpawnCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        '_,
        VisibilitySpawnCatalogOutcomeLikeCpp<GameObjectVisibilityPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            load_rows(
                &self.world_db,
                bounds_statement_like_cpp(WorldStatements::SEL_GAMEOBJECTS_IN_RANGE, request),
                "gameobject_visibility",
                decode_gameobject,
            )
            .await
        })
    }
}

async fn load_rows<T>(
    db: &WorldDatabase,
    statement: PreparedStatement,
    table: &str,
    decode: fn(&[NativeFieldLikeCpp]) -> Result<T>,
) -> VisibilitySpawnCatalogOutcomeLikeCpp<T> {
    let result = match db.query(&statement).await {
        Ok(result) => result,
        Err(error) => {
            return VisibilitySpawnCatalogOutcomeLikeCpp::Failed {
                reason: error.to_string(),
            };
        }
    };
    match collect_rows_like_cpp(result, table, decode) {
        Ok(rows) => VisibilitySpawnCatalogOutcomeLikeCpp::Loaded(rows),
        Err(error) => VisibilitySpawnCatalogOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SqlParam, StatementDef};

    #[test]
    fn visibility_catalog_preserves_statement_identity_and_bounds_bind_order_like_cpp() {
        let request = VisibilitySpawnCatalogRequestLikeCpp {
            map_id: 530,
            x_min: -42.5,
            x_max: 15.25,
            y_min: 7.0,
            y_max: 99.75,
        };

        for statement_id in [
            WorldStatements::SEL_CREATURES_IN_RANGE,
            WorldStatements::SEL_GAMEOBJECTS_IN_RANGE,
        ] {
            let statement = bounds_statement_like_cpp(statement_id, request);
            assert_eq!(statement.sql(), statement_id.sql());
            assert_eq!(
                statement.params(),
                [
                    SqlParam::U16(530),
                    SqlParam::F32(-42.5),
                    SqlParam::F32(15.25),
                    SqlParam::F32(7.0),
                    SqlParam::F32(99.75),
                ]
            );
        }
        assert!(
            !WorldStatements::SEL_CREATURES_IN_RANGE
                .sql()
                .contains("COALESCE(ctm.DisplayScale, 1.0)")
        );
        assert!(
            !WorldStatements::SEL_GAMEOBJECTS_IN_RANGE
                .sql()
                .contains("COALESCE(goo.flags, gta.flags, 0)")
        );
    }

    #[test]
    fn visibility_row_mappers_decode_signed_min_level_float_scale_identity_quat_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        let mut creature_fields = vec![Native::UInt32(0); 55];
        creature_fields[0] = Native::UInt64(9001);
        creature_fields[1] = Native::UInt32(448);
        for col in [2, 3, 4, 5, 16, 17, 18, 39] {
            creature_fields[col] = Native::Float(1.5);
        }
        creature_fields[9] = Native::Int8(75); // TINYINT signed MinLevel
        creature_fields[11] = Native::UInt16(14);
        creature_fields[12] = Native::UInt64(1);
        creature_fields[19] = Native::UInt8(1);
        creature_fields[28] = Native::UInt8(0);
        creature_fields[29] = Native::Int32(169);
        creature_fields[31] = Native::Int32(-1);
        for col in 32..=38 {
            creature_fields[col] = Native::Null;
        }
        creature_fields[40] = Native::UInt64(2);
        creature_fields[42] = Native::Float(1.25); // raw FLOAT DisplayScale
        creature_fields[43] = Native::UInt8(1);
        creature_fields[44] = Native::UInt8(1);
        for col in 45..=48 {
            creature_fields[col] = Native::Null;
        }
        creature_fields[49] = Native::Int8(-1);
        creature_fields[51] = Native::Text("0".into());
        creature_fields[52] = Native::Null;
        creature_fields[53] = Native::Text(String::new());
        let creature = decode_creature(&creature_fields).unwrap();
        assert_eq!(creature.min_level, 75);
        assert_eq!(creature.template_display_scale, 1.25);
        assert_eq!(creature.ground_movement_type, 1);
        assert!(creature.swim_allowed);
        assert_eq!(creature.interaction_pause_timer_ms, 180_000);
        assert_eq!(creature.string_id, None);

        creature_fields[42] = Native::Double(0.1);
        assert!(decode_creature(&creature_fields).is_err());

        let mut go_fields = vec![Native::Int32(0); 62];
        go_fields[0] = Native::UInt64(7001);
        go_fields[1] = Native::UInt32(123);
        for col in [2, 3, 4, 5, 6, 7, 8, 9, 15] {
            go_fields[col] = Native::Float(1.0);
        }
        go_fields[10] = Native::UInt8(255);
        go_fields[11] = Native::UInt8(1);
        go_fields[12] = Native::UInt8(15);
        go_fields[13] = Native::UInt32(456);
        go_fields[14] = Native::Text("Transport".into());
        go_fields[51] = Native::UInt8(0);
        go_fields[52] = Native::Int32(0);
        go_fields[53] = Native::Int32(0);
        go_fields[54] = Native::Int32(-1);
        go_fields[55] = Native::UInt32(0x20);
        go_fields[56] = Native::UInt16(35);
        go_fields[57] = Native::Int32(1);
        for col in 58..=61 {
            go_fields[col] = Native::Null;
        }
        let go = decode_gameobject(&go_fields).unwrap();
        assert_eq!(go.effective_flags, 0x20);
        assert_eq!(go.effective_faction, 35);
        assert!(go.override_source_known);
        assert_eq!(go.parent_rotation, [0.0, 0.0, 0.0, 1.0]);

        go_fields[55] = Native::Unsupported("NEWDECIMAL".into());
        assert!(decode_gameobject(&go_fields).is_err());
    }
}
