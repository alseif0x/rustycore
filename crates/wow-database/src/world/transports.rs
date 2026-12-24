// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Startup loader for `world.transports` joined with `gameobject_template` (`type = 15`,
//! `TransportMgr::LoadTransportTemplates` / `LoadTransportSpawns`, Wave P2.207).

use anyhow::Result;

use crate::WorldDatabase;
use crate::field_like_cpp::FieldRowLikeCpp;
use crate::params::PreparedStatement;
use crate::result::collect_rows_like_cpp;
use crate::statements::WorldStatements;
use wow_persistence::PlayerLoginTransportLoadRowLikeCpp;

/// Load all continent `GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT` (`type = 15`) spawn rows from
/// `world.transports` using the canonical `WorldStatements::SEL_LOGIN_TRANSPORTS` statement.
pub async fn load_world_motion_transport_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<PlayerLoginTransportLoadRowLikeCpp>> {
    let stmt = PreparedStatement::for_statement(WorldStatements::SEL_LOGIN_TRANSPORTS);
    let result = world_db.query(&stmt).await?;
    collect_rows_like_cpp(result, "transports", |row| {
        let move_speed: i32 = row.get_like_cpp(8, "gameobject_template.Data1")?;
        let accel_rate: i32 = row.get_like_cpp(9, "gameobject_template.Data2")?;
        let allow_stopping: i32 = row.get_like_cpp(10, "gameobject_template.Data8")?;
        Ok(PlayerLoginTransportLoadRowLikeCpp {
            guid_low: row.get_like_cpp(0, "transports.guid")?,
            entry: row.get_like_cpp(1, "transports.entry")?,
            phase_use_flags: row.get_like_cpp(2, "transports.phaseUseFlags")?,
            phase_id: row.get_like_cpp(3, "transports.phaseid")?,
            phase_group_id: row.get_like_cpp(4, "transports.phasegroup")?,
            display_id: row.get_like_cpp(5, "gameobject_template.displayId")?,
            scale: row.get_like_cpp(6, "gameobject_template.size")?,
            taxi_path_id: row.get_like_cpp(7, "gameobject_template.Data0")?,
            move_speed: move_speed.max(1) as u32,
            accel_rate: accel_rate.max(1) as u32,
            allow_stopping: allow_stopping != 0,
            gameobject_flags: row.get_like_cpp(11, "gameobject_overrides.flags")?,
            faction_template: row.get_like_cpp(12, "gameobject_overrides.faction")?,
        })
    })
}
