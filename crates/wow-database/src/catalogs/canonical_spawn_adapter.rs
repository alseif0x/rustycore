//! MariaDB adapter for the staged canonical spawn startup catalog.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    AreaTriggerSpawnPersistenceRowLikeCpp, CanonicalSpawnCatalogLoadOutcomeLikeCpp,
    CanonicalSpawnCatalogPersistencePortLikeCpp, CreatureFormationPersistenceRowLikeCpp,
    CreatureSpawnPersistenceRowLikeCpp, GameObjectSpawnPersistenceRowLikeCpp,
    LinkedRespawnPersistenceRowLikeCpp, PersistenceFutureLikeCpp,
    PoolAutospawnCandidatePersistenceRowLikeCpp, PoolMemberKindPersistenceLikeCpp,
    PoolMemberPersistenceRowLikeCpp, PoolTemplatePersistenceRowLikeCpp,
    SpawnGroupMemberPersistenceRowLikeCpp, WaypointPathCatalogLikeCpp,
    WaypointPathNodePersistenceRowLikeCpp, WaypointPathPersistenceRowLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{WorldDatabase, WorldStatements};

const CREATURE_GROUND_MOVEMENT_RUN_LIKE_CPP: u8 = 1;
const CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP: u32 = 180_000;

async fn query_rows_like_cpp<T>(
    db: &WorldDatabase,
    statement: WorldStatements,
    table: &str,
    decode: impl FnMut(&[NativeFieldLikeCpp]) -> Result<T>,
) -> Result<Vec<T>> {
    let result = db.query(&db.prepare(statement)).await?;
    collect_rows_like_cpp(result, table, decode)
}

fn creature_spawntimesecs_to_i32_like_cpp(value: u32) -> Result<i32> {
    i32::try_from(value).map_err(|_| {
        anyhow::anyhow!(
            "creature.spawntimesecs value {value} exceeds the represented int32 SpawnData domain"
        )
    })
}

fn pool_member_kind_raw_like_cpp(kind: PoolMemberKindPersistenceLikeCpp) -> u8 {
    match kind {
        PoolMemberKindPersistenceLikeCpp::Creature => 0,
        PoolMemberKindPersistenceLikeCpp::GameObject => 1,
        PoolMemberKindPersistenceLikeCpp::Pool => 2,
    }
}

fn map_creature_spawn_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<CreatureSpawnPersistenceRowLikeCpp> {
    let spawn_time_secs: u32 = row.get_like_cpp(9, "creature.spawntimesecs")?;
    Ok(CreatureSpawnPersistenceRowLikeCpp {
        spawn_id: row.get_like_cpp(0, "creature.guid")?,
        entry: row.get_like_cpp(1, "creature.id")?,
        map_id: row.get_like_cpp(2, "creature.map")?,
        x: row.get_like_cpp(3, "creature.position_x")?,
        y: row.get_like_cpp(4, "creature.position_y")?,
        z: row.get_like_cpp(5, "creature.position_z")?,
        orientation: row.get_like_cpp(6, "creature.orientation")?,
        model_id: row.get_like_cpp(7, "creature.modelid")?,
        equipment_id: row.get_like_cpp(8, "creature.equipment_id")?,
        spawn_time_secs: creature_spawntimesecs_to_i32_like_cpp(spawn_time_secs)?,
        wander_distance: row.get_like_cpp(10, "creature.wander_distance")?,
        curhealth: row.get_like_cpp(12, "creature.curhealth")?,
        curmana: row.get_like_cpp(13, "creature.curmana")?,
        movement_type: row.get_like_cpp(14, "creature.MovementType")?,
        spawn_difficulties: row.get_string_like_cpp(15, "creature.spawnDifficulties")?,
        event_entry: row.get_like_cpp(16, "game_event_creature.eventEntry")?,
        pool_id: row.get_like_cpp(17, "pool_members.poolSpawnId")?,
        npc_flags: row.get_nullable_like_cpp(18, "creature.npcflag")?,
        unit_flags: row.get_nullable_like_cpp(19, "creature.unit_flags")?,
        unit_flags2: row.get_nullable_like_cpp(20, "creature.unit_flags2")?,
        unit_flags3: row.get_nullable_like_cpp(21, "creature.unit_flags3")?,
        phase_use_flags: row.get_like_cpp(22, "creature.phaseUseFlags")?,
        phase_id: row.get_like_cpp(23, "creature.phaseid")?,
        phase_group: row.get_like_cpp(24, "creature.phasegroup")?,
        terrain_swap_map: row.get_like_cpp(25, "creature.terrainSwapMap")?,
        script_name: row.get_string_like_cpp(26, "creature.ScriptName")?,
        string_id: row.get_string_like_cpp(27, "creature.StringId")?,
        ground_movement_type: row
            .get_nullable_like_cpp(28, "creature_movement.Ground")?
            .unwrap_or(CREATURE_GROUND_MOVEMENT_RUN_LIKE_CPP),
        swim_allowed: row
            .get_nullable_like_cpp::<u8>(29, "creature_movement.Swim")?
            .unwrap_or(1)
            != 0,
        flight_movement_type: row
            .get_nullable_like_cpp(30, "creature_movement.Flight")?
            .unwrap_or(0),
        rooted: row
            .get_nullable_like_cpp::<u8>(31, "creature_movement.Rooted")?
            .unwrap_or(0)
            != 0,
        chase_movement_type: row
            .get_nullable_like_cpp(32, "creature_movement.Chase")?
            .unwrap_or(0),
        random_movement_type: row
            .get_nullable_like_cpp(33, "creature_movement.Random")?
            .unwrap_or(0),
        interaction_pause_timer_ms: row
            .get_nullable_like_cpp(34, "creature_movement.InteractionPauseTimer")?
            .unwrap_or(CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP),
    })
}

fn map_waypoint_path_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<WaypointPathPersistenceRowLikeCpp> {
    Ok(WaypointPathPersistenceRowLikeCpp {
        path_id: row.get_like_cpp(0, "waypoint_path.PathId")?,
        move_type: row.get_like_cpp(1, "waypoint_path.MoveType")?,
        flags: row.get_like_cpp(2, "waypoint_path.Flags")?,
    })
}

fn map_waypoint_path_node_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<WaypointPathNodePersistenceRowLikeCpp> {
    Ok(WaypointPathNodePersistenceRowLikeCpp {
        path_id: row.get_like_cpp(0, "waypoint_path_node.PathId")?,
        node_id: row.get_like_cpp(1, "waypoint_path_node.NodeId")?,
        x: row.get_like_cpp(2, "waypoint_path_node.PositionX")?,
        y: row.get_like_cpp(3, "waypoint_path_node.PositionY")?,
        z: row.get_like_cpp(4, "waypoint_path_node.PositionZ")?,
        orientation: row.get_nullable_like_cpp(5, "waypoint_path_node.Orientation")?,
        delay: row.get_like_cpp(6, "waypoint_path_node.Delay")?,
    })
}

fn map_formation_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<CreatureFormationPersistenceRowLikeCpp> {
    let point_1: u16 = row.get_like_cpp(5, "creature_formations.point_1")?;
    let point_2: u16 = row.get_like_cpp(6, "creature_formations.point_2")?;
    Ok(CreatureFormationPersistenceRowLikeCpp {
        leader_spawn_id: row.get_like_cpp(0, "creature_formations.leaderGUID")?,
        member_spawn_id: row.get_like_cpp(1, "creature_formations.memberGUID")?,
        dist: row.get_like_cpp(2, "creature_formations.dist")?,
        angle_degrees: row.get_like_cpp(3, "creature_formations.angle")?,
        group_ai: row.get_like_cpp(4, "creature_formations.groupAI")?,
        point_1: u32::from(point_1),
        point_2: u32::from(point_2),
    })
}

fn map_gameobject_spawn_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<GameObjectSpawnPersistenceRowLikeCpp> {
    Ok(GameObjectSpawnPersistenceRowLikeCpp {
        spawn_id: row.get_like_cpp(0, "gameobject.guid")?,
        entry: row.get_like_cpp(1, "gameobject.id")?,
        map_id: row.get_like_cpp(2, "gameobject.map")?,
        x: row.get_like_cpp(3, "gameobject.position_x")?,
        y: row.get_like_cpp(4, "gameobject.position_y")?,
        z: row.get_like_cpp(5, "gameobject.position_z")?,
        orientation: row.get_like_cpp(6, "gameobject.orientation")?,
        rotation: [
            row.get_like_cpp(7, "gameobject.rotation0")?,
            row.get_like_cpp(8, "gameobject.rotation1")?,
            row.get_like_cpp(9, "gameobject.rotation2")?,
            row.get_like_cpp(10, "gameobject.rotation3")?,
        ],
        spawn_time_secs: row.get_like_cpp(11, "gameobject.spawntimesecs")?,
        anim_progress: row.get_like_cpp(12, "gameobject.animprogress")?,
        state: row.get_like_cpp(13, "gameobject.state")?,
        spawn_difficulties: row.get_string_like_cpp(14, "gameobject.spawnDifficulties")?,
        event_entry: row.get_like_cpp(15, "game_event_gameobject.eventEntry")?,
        pool_id: row.get_like_cpp(16, "pool_members.poolSpawnId")?,
        phase_use_flags: row.get_like_cpp(17, "gameobject.phaseUseFlags")?,
        phase_id: row.get_like_cpp(18, "gameobject.phaseid")?,
        phase_group: row.get_like_cpp(19, "gameobject.phasegroup")?,
        terrain_swap_map: row.get_like_cpp(20, "gameobject.terrainSwapMap")?,
        script_name: row.get_string_like_cpp(21, "gameobject.ScriptName")?,
        string_id: row.get_string_like_cpp(22, "gameobject.StringId")?,
    })
}

fn map_area_trigger_spawn_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<AreaTriggerSpawnPersistenceRowLikeCpp> {
    Ok(AreaTriggerSpawnPersistenceRowLikeCpp {
        spawn_id: row.get_like_cpp(0, "areatrigger.SpawnId")?,
        create_properties_id: row.get_like_cpp(1, "areatrigger.AreaTriggerCreatePropertiesId")?,
        is_custom: row.get_like_cpp::<u8>(2, "areatrigger.IsCustom")? != 0,
        map_id: row.get_like_cpp(3, "areatrigger.MapId")?,
        spawn_difficulties: row.get_string_like_cpp(4, "areatrigger.SpawnDifficulties")?,
        x: row.get_like_cpp(5, "areatrigger.PosX")?,
        y: row.get_like_cpp(6, "areatrigger.PosY")?,
        z: row.get_like_cpp(7, "areatrigger.PosZ")?,
        orientation: row.get_like_cpp(8, "areatrigger.Orientation")?,
        phase_use_flags: row.get_like_cpp(9, "areatrigger.PhaseUseFlags")?,
        phase_id: row.get_like_cpp(10, "areatrigger.PhaseId")?,
        phase_group: row.get_like_cpp(11, "areatrigger.PhaseGroup")?,
        spell_for_visuals: row.get_nullable_like_cpp(12, "areatrigger.SpellForVisuals")?,
        script_name: row.get_string_like_cpp(13, "areatrigger.ScriptName")?,
    })
}

fn map_linked_respawn_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<LinkedRespawnPersistenceRowLikeCpp> {
    Ok(LinkedRespawnPersistenceRowLikeCpp {
        guid: row.get_like_cpp(0, "linked_respawn.guid")?,
        linked_guid: row.get_like_cpp(1, "linked_respawn.linkedGuid")?,
        link_type: row.get_like_cpp(2, "linked_respawn.linkType")?,
    })
}

fn map_pool_member_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PoolMemberPersistenceRowLikeCpp> {
    Ok(PoolMemberPersistenceRowLikeCpp {
        spawn_id: row.get_like_cpp(0, "pool_members.spawnId")?,
        pool_spawn_id: row.get_like_cpp(1, "pool_members.poolSpawnId")?,
        chance: row.get_like_cpp(2, "pool_members.chance")?,
    })
}

fn map_pool_template_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PoolTemplatePersistenceRowLikeCpp> {
    Ok(PoolTemplatePersistenceRowLikeCpp {
        entry: row.get_like_cpp(0, "pool_template.entry")?,
        max_limit: row.get_like_cpp(1, "pool_template.max_limit")?,
    })
}

fn map_pool_autospawn_candidate_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PoolAutospawnCandidatePersistenceRowLikeCpp> {
    Ok(PoolAutospawnCandidatePersistenceRowLikeCpp {
        pool_entry: row.get_like_cpp(0, "pool_template.entry")?,
        child_pool_id: row.get_like_cpp(1, "pool_members.spawnId")?,
        mother_pool_id: row.get_like_cpp(2, "pool_members.poolSpawnId")?,
    })
}

fn map_spawn_group_member_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<SpawnGroupMemberPersistenceRowLikeCpp> {
    Ok(SpawnGroupMemberPersistenceRowLikeCpp {
        group_id: row.get_like_cpp(0, "spawn_group.groupId")?,
        spawn_type: row.get_like_cpp(1, "spawn_group.spawnType")?,
        spawn_id: row.get_like_cpp(2, "spawn_group.spawnId")?,
    })
}

async fn load_creature_spawns_like_cpp(
    db: &WorldDatabase,
) -> Result<Vec<CreatureSpawnPersistenceRowLikeCpp>> {
    query_rows_like_cpp(
        db,
        WorldStatements::SEL_CREATURE_SPAWNS,
        "creature",
        map_creature_spawn_row_like_cpp,
    )
    .await
}

async fn load_waypoints_like_cpp(db: &WorldDatabase) -> Result<WaypointPathCatalogLikeCpp> {
    let paths = query_rows_like_cpp(
        db,
        WorldStatements::SEL_WAYPOINT_PATHS,
        "waypoint_path",
        map_waypoint_path_row_like_cpp,
    )
    .await?;
    let nodes = query_rows_like_cpp(
        db,
        WorldStatements::SEL_WAYPOINT_PATH_NODES,
        "waypoint_path_node",
        map_waypoint_path_node_row_like_cpp,
    )
    .await?;
    Ok(WaypointPathCatalogLikeCpp { paths, nodes })
}

async fn load_formations_like_cpp(
    db: &WorldDatabase,
) -> Result<Vec<CreatureFormationPersistenceRowLikeCpp>> {
    query_rows_like_cpp(
        db,
        WorldStatements::SEL_CREATURE_FORMATIONS,
        "creature_formations",
        map_formation_row_like_cpp,
    )
    .await
}

async fn load_gameobjects_like_cpp(
    db: &WorldDatabase,
) -> Result<Vec<GameObjectSpawnPersistenceRowLikeCpp>> {
    query_rows_like_cpp(
        db,
        WorldStatements::SEL_GAMEOBJECT_SPAWNS,
        "gameobject",
        map_gameobject_spawn_row_like_cpp,
    )
    .await
}

async fn load_area_triggers_like_cpp(
    db: &WorldDatabase,
) -> Result<Vec<AreaTriggerSpawnPersistenceRowLikeCpp>> {
    query_rows_like_cpp(
        db,
        WorldStatements::SEL_AREATRIGGER_SPAWNS,
        "areatrigger",
        map_area_trigger_spawn_row_like_cpp,
    )
    .await
}

async fn load_linked_like_cpp(
    db: &WorldDatabase,
) -> Result<Vec<LinkedRespawnPersistenceRowLikeCpp>> {
    query_rows_like_cpp(
        db,
        WorldStatements::SEL_LINKED_RESPAWNS,
        "linked_respawn",
        map_linked_respawn_row_like_cpp,
    )
    .await
}

async fn load_pool_members_like_cpp(
    db: &WorldDatabase,
    kind: u8,
) -> Result<Vec<PoolMemberPersistenceRowLikeCpp>> {
    let mut statement = db.prepare(WorldStatements::SEL_POOL_MEMBERS_BY_TYPE);
    statement.set_u8(0, kind);
    let result = db.query(&statement).await?;
    collect_rows_like_cpp(result, "pool_members", map_pool_member_row_like_cpp)
}

fn classify_like_cpp<T>(result: Result<T>) -> CanonicalSpawnCatalogLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

pub struct MariaDbCanonicalSpawnCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
}

impl MariaDbCanonicalSpawnCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self { world_db }
    }
}

impl CanonicalSpawnCatalogPersistencePortLikeCpp
    for MariaDbCanonicalSpawnCatalogPersistenceAdapterLikeCpp
{
    fn load_creature_spawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<CreatureSpawnPersistenceRowLikeCpp>>,
    > {
        Box::pin(
            async move { classify_like_cpp(load_creature_spawns_like_cpp(&self.world_db).await) },
        )
    }
    fn load_waypoint_paths_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<WaypointPathCatalogLikeCpp>,
    > {
        Box::pin(async move { classify_like_cpp(load_waypoints_like_cpp(&self.world_db).await) })
    }
    fn load_creature_formations_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<CreatureFormationPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move { classify_like_cpp(load_formations_like_cpp(&self.world_db).await) })
    }
    fn load_gameobject_spawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<GameObjectSpawnPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move { classify_like_cpp(load_gameobjects_like_cpp(&self.world_db).await) })
    }
    fn load_area_trigger_spawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<AreaTriggerSpawnPersistenceRowLikeCpp>>,
    > {
        Box::pin(
            async move { classify_like_cpp(load_area_triggers_like_cpp(&self.world_db).await) },
        )
    }
    fn load_linked_respawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<LinkedRespawnPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move { classify_like_cpp(load_linked_like_cpp(&self.world_db).await) })
    }
    fn load_pool_templates_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolTemplatePersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(
                query_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_POOL_TEMPLATES,
                    "pool_template",
                    map_pool_template_row_like_cpp,
                )
                .await,
            )
        })
    }
    fn load_pool_members_like_cpp(
        &self,
        kind: PoolMemberKindPersistenceLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolMemberPersistenceRowLikeCpp>>,
    > {
        let kind = pool_member_kind_raw_like_cpp(kind);
        Box::pin(async move {
            classify_like_cpp(load_pool_members_like_cpp(&self.world_db, kind).await)
        })
    }
    fn load_pool_autospawn_candidates_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolAutospawnCandidatePersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(
                query_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_POOL_AUTOSPAWN_CANDIDATES,
                    "pool_autospawn_candidates",
                    map_pool_autospawn_candidate_row_like_cpp,
                )
                .await,
            )
        })
    }
    fn load_spawn_group_members_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<SpawnGroupMemberPersistenceRowLikeCpp>>,
    > {
        Box::pin(async move {
            classify_like_cpp(
                query_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_SPAWN_GROUP_MEMBERS,
                    "spawn_group",
                    map_spawn_group_member_row_like_cpp,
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

    #[test]
    fn represented_integer_domains_and_defaults_stay_exact() {
        assert_eq!(creature_spawntimesecs_to_i32_like_cpp(0).unwrap(), 0);
        assert_eq!(
            creature_spawntimesecs_to_i32_like_cpp(i32::MAX as u32).unwrap(),
            i32::MAX
        );
        assert!(creature_spawntimesecs_to_i32_like_cpp(i32::MAX as u32 + 1).is_err());
        assert_eq!(CREATURE_GROUND_MOVEMENT_RUN_LIKE_CPP, 1);
        assert_eq!(CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP, 180_000);
    }

    #[test]
    fn pool_member_kinds_keep_the_cpp_statement_discriminators() {
        assert_eq!(
            pool_member_kind_raw_like_cpp(PoolMemberKindPersistenceLikeCpp::Creature),
            0
        );
        assert_eq!(
            pool_member_kind_raw_like_cpp(PoolMemberKindPersistenceLikeCpp::GameObject),
            1
        );
        assert_eq!(
            pool_member_kind_raw_like_cpp(PoolMemberKindPersistenceLikeCpp::Pool),
            2
        );
    }

    #[test]
    fn canonical_spawn_statements_keep_the_staged_manifest() {
        let statements = [
            WorldStatements::SEL_CREATURE_SPAWNS,
            WorldStatements::SEL_WAYPOINT_PATHS,
            WorldStatements::SEL_WAYPOINT_PATH_NODES,
            WorldStatements::SEL_CREATURE_FORMATIONS,
            WorldStatements::SEL_GAMEOBJECT_SPAWNS,
            WorldStatements::SEL_AREATRIGGER_SPAWNS,
            WorldStatements::SEL_LINKED_RESPAWNS,
            WorldStatements::SEL_POOL_TEMPLATES,
            WorldStatements::SEL_POOL_MEMBERS_BY_TYPE,
            WorldStatements::SEL_POOL_MEMBERS_BY_TYPE,
            WorldStatements::SEL_POOL_MEMBERS_BY_TYPE,
            WorldStatements::SEL_POOL_AUTOSPAWN_CANDIDATES,
            WorldStatements::SEL_SPAWN_GROUP_MEMBERS,
        ];
        assert!(
            statements
                .into_iter()
                .all(|statement| !statement.sql().is_empty())
        );
    }

    #[test]
    fn canonical_spawn_row_mappers_preserve_movement_defaults_and_fail_closed() {
        use NativeFieldLikeCpp as Native;

        let mut fields = vec![
            Native::UInt64(1001),
            Native::UInt32(448),
            Native::UInt16(0),
            Native::Float(1.0),
            Native::Float(2.0),
            Native::Float(3.0),
            Native::Float(0.5),
            Native::UInt32(0),
            Native::Int8(-1),
            Native::UInt32(300),
            Native::Float(5.0),
            Native::UInt32(0),
            Native::UInt32(100),
            Native::UInt32(0),
            Native::UInt8(1),
            Native::Text("0".into()),
            Native::Int8(-5),
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::UInt8(0),
            Native::Int32(0),
            Native::Int32(0),
            Native::Int32(-1),
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Null,
        ];
        let spawn = map_creature_spawn_row_like_cpp(&fields).unwrap();
        assert_eq!(spawn.equipment_id, -1);
        assert_eq!(spawn.event_entry, -5);
        assert_eq!(spawn.ground_movement_type, 1);
        assert!(spawn.swim_allowed);
        assert_eq!(spawn.interaction_pause_timer_ms, 180_000);

        fields[28] = Native::Unsupported("NEWDECIMAL".into());
        assert!(map_creature_spawn_row_like_cpp(&fields).is_err());

        let at = map_area_trigger_spawn_row_like_cpp(&[
            Native::UInt64(50),
            Native::UInt32(12),
            Native::UInt8(1),
            Native::UInt32(571),
            Native::Text("0".into()),
            Native::Float(1.0),
            Native::Float(2.0),
            Native::Float(3.0),
            Native::Float(0.0),
            Native::Null,
            Native::Null,
            Native::Null,
            Native::Int32(999),
            Native::Text("at_script".into()),
        ])
        .unwrap();
        assert!(at.is_custom);
        assert_eq!(at.spell_for_visuals, Some(999));
    }
}
