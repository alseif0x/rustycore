//! World transport read statements and row decoding.
//! Private MariaDB implementation; no semantic port or transaction changes.

use anyhow::Result;

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::params::PreparedStatement;
use crate::result::collect_rows_like_cpp;
use crate::statements::WorldStatements;
use wow_persistence::{PlayerLoginTransportLoadRequestLikeCpp, PlayerLoginTransportLoadRowLikeCpp};

pub(super) fn player_login_transport_load_statement_like_cpp(
    request: PlayerLoginTransportLoadRequestLikeCpp,
) -> PreparedStatement {
    match request {
        PlayerLoginTransportLoadRequestLikeCpp::All => {
            PreparedStatement::for_statement(WorldStatements::SEL_LOGIN_TRANSPORTS)
        }
        PlayerLoginTransportLoadRequestLikeCpp::ByGuid { guid_low } => {
            let mut statement =
                PreparedStatement::for_statement(WorldStatements::SEL_LOGIN_TRANSPORT_BY_GUID);
            statement.set_u64(0, guid_low);
            statement
        }
    }
}

pub(super) fn map_login_transport_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerLoginTransportLoadRowLikeCpp> {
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
}

pub(super) fn player_login_transport_load_rows_like_cpp(
    result: crate::SqlResult,
) -> Result<Vec<PlayerLoginTransportLoadRowLikeCpp>> {
    collect_rows_like_cpp(result, "transports", map_login_transport_row_like_cpp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_like_cpp::NativeFieldLikeCpp as Native;

    #[test]
    fn login_transport_row_mapper_decodes_two_column_coalesce_and_fails_closed() {
        let row = map_login_transport_row_like_cpp(&[
            Native::UInt64(7),
            Native::UInt32(176231),
            Native::UInt8(0),
            Native::Int32(0),
            Native::Int32(0),
            Native::UInt32(3015),
            Native::Float(1.0),
            Native::Int32(42),
            Native::Int32(30),
            Native::Int32(1),
            Native::Int32(1),
            Native::UInt32(0x28),
            Native::UInt16(35),
        ])
        .unwrap();
        assert_eq!(row.guid_low, 7);
        assert_eq!(row.taxi_path_id, 42);
        assert_eq!(row.move_speed, 30);
        assert!(row.allow_stopping);
        assert_eq!(row.gameobject_flags, 0x28);
        assert_eq!(row.faction_template, 35);

        let null_overrides = map_login_transport_row_like_cpp(&[
            Native::UInt64(8),
            Native::UInt32(176231),
            Native::UInt8(0),
            Native::Int32(0),
            Native::Int32(0),
            Native::UInt32(3015),
            Native::Float(1.0),
            Native::Int32(42),
            Native::Int32(0),
            Native::Int32(0),
            Native::Int32(0),
            Native::Null,
            Native::Null,
        ])
        .unwrap();
        assert_eq!(null_overrides.move_speed, 1);
        assert_eq!(null_overrides.accel_rate, 1);
        assert_eq!(null_overrides.gameobject_flags, 0);
        assert_eq!(null_overrides.faction_template, 0);

        assert!(
            map_login_transport_row_like_cpp(&[
                Native::UInt64(8),
                Native::UInt32(176231),
                Native::UInt8(0),
                Native::Int32(0),
                Native::Int32(0),
                Native::UInt32(3015),
                Native::Float(1.0),
                Native::Int32(42),
                Native::Int32(30),
                Native::Int32(1),
                Native::Int32(0),
                Native::Unsupported("NEWDECIMAL".into()),
                Native::Null,
            ])
            .is_err()
        );
    }
}
