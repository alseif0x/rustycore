// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Startup loader for `world.game_weather` (`WeatherMgr::LoadWeatherData`,
//! `WeatherMgr.cpp:43-102`, Wave P2.206 / `#48`).

use sqlx::Row;

use crate::WorldDatabase;

/// Raw row decoded from `world.game_weather` (`WeatherMgr.cpp:49-54`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameWeatherRowLikeCpp {
    pub zone_id: u32,
    /// `[spring, summer, fall, winter]` of `(rain_chance, snow_chance, storm_chance)`.
    pub seasons: [(u8, u8, u8); 4],
    pub script_name: String,
}

const LOAD_GAME_WEATHER_SQL: &str = "\
SELECT zone, \
       spring_rain_chance, spring_snow_chance, spring_storm_chance, \
       summer_rain_chance, summer_snow_chance, summer_storm_chance, \
       fall_rain_chance, fall_snow_chance, fall_storm_chance, \
       winter_rain_chance, winter_snow_chance, winter_storm_chance, \
       ScriptName \
FROM game_weather";

/// Load all rows from `world.game_weather`.
///
/// Mirrors C++ `WeatherMgr::LoadWeatherData` (`WeatherMgr.cpp:49-101`): returns
/// an empty `Vec` if the table has 0 rows; any chance `> 100` is sanitized to `25`
/// by the consumer (`WeatherSeasonChancesLikeCpp::sanitized_like_cpp`).
pub async fn load_game_weather_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<GameWeatherRowLikeCpp>, sqlx::Error> {
    let rows = sqlx::query(LOAD_GAME_WEATHER_SQL)
        .fetch_all(world_db.pool())
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let zone_id: u32 = row.try_get::<u32, _>(0).unwrap_or_else(|_| {
            row.try_get::<i64, _>(0)
                .map(|v| v.clamp(0, i64::from(u32::MAX)) as u32)
                .unwrap_or(0)
        });
        let read_u8 = |idx: usize| -> u8 {
            row.try_get::<u8, _>(idx).unwrap_or_else(|_| {
                row.try_get::<i64, _>(idx)
                    .map(|v| v.clamp(0, i64::from(u8::MAX)) as u8)
                    .unwrap_or(0)
            })
        };
        let seasons = [
            (read_u8(1), read_u8(2), read_u8(3)),
            (read_u8(4), read_u8(5), read_u8(6)),
            (read_u8(7), read_u8(8), read_u8(9)),
            (read_u8(10), read_u8(11), read_u8(12)),
        ];
        let script_name = row.try_get::<String, _>(13).unwrap_or_default();
        out.push(GameWeatherRowLikeCpp {
            zone_id,
            seasons,
            script_name,
        });
    }
    Ok(out)
}
