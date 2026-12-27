// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dynamic per-zone weather state machine and `WeatherMgr` data store
//! (`WeatherMgr.cpp:30-104`, `Weather.cpp:32-321`, `Map.cpp:3851-3945`, Wave P2.206 / `#48`).

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use wow_core::urand_like_cpp;

/// C++ `WEATHER_SEASONS = 4` (spring, summer, fall, winter).
pub const WEATHER_SEASONS_LIKE_CPP: usize = 4;
/// C++ `CONFIG_INTERVAL_CHANGEWEATHER` default: `10 * MINUTE * IN_MILLISECONDS` (`World.cpp:840`).
pub const DEFAULT_CHANGE_WEATHER_INTERVAL_MS_LIKE_CPP: u32 = 10 * 60 * 1_000;

/// C++ `WeatherState` numeric IDs (`Weather.h:45-62`, matching `wow_packet::packets::misc::WEATHER_STATE_*`).
pub const WEATHER_STATE_FINE_LIKE_CPP: u32 = 0;
pub const WEATHER_STATE_LIGHT_RAIN_LIKE_CPP: u32 = 3;
pub const WEATHER_STATE_MEDIUM_RAIN_LIKE_CPP: u32 = 4;
pub const WEATHER_STATE_HEAVY_RAIN_LIKE_CPP: u32 = 5;
pub const WEATHER_STATE_LIGHT_SNOW_LIKE_CPP: u32 = 6;
pub const WEATHER_STATE_MEDIUM_SNOW_LIKE_CPP: u32 = 7;
pub const WEATHER_STATE_HEAVY_SNOW_LIKE_CPP: u32 = 8;
pub const WEATHER_STATE_LIGHT_SANDSTORM_LIKE_CPP: u32 = 22;
pub const WEATHER_STATE_MEDIUM_SANDSTORM_LIKE_CPP: u32 = 41;
pub const WEATHER_STATE_HEAVY_SANDSTORM_LIKE_CPP: u32 = 42;
pub const WEATHER_STATE_THUNDERS_LIKE_CPP: u32 = 86;
pub const WEATHER_STATE_BLACKRAIN_LIKE_CPP: u32 = 90;

/// C++ `WeatherType` (`Weather.h:29-39`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum WeatherTypeLikeCpp {
    #[default]
    Fine = 0,
    Rain = 1,
    Snow = 2,
    Storm = 3,
    Thunders = 86,
    BlackRain = 90,
}

impl WeatherTypeLikeCpp {
    #[must_use]
    pub const fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Fine),
            1 => Some(Self::Rain),
            2 => Some(Self::Snow),
            3 => Some(Self::Storm),
            86 => Some(Self::Thunders),
            90 => Some(Self::BlackRain),
            _ => None,
        }
    }
}

/// C++ `WeatherSeasonChances` (`Weather.h:64-69`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WeatherSeasonChancesLikeCpp {
    pub rain_chance: u8,
    pub snow_chance: u8,
    pub storm_chance: u8,
}

impl WeatherSeasonChancesLikeCpp {
    /// C++ `WeatherMgr::LoadWeatherData` (`WeatherMgr.cpp:76-92`): clamp any chance `> 100` to `25`.
    #[must_use]
    pub const fn sanitized_like_cpp(rain: u8, snow: u8, storm: u8) -> Self {
        Self {
            rain_chance: if rain > 100 { 25 } else { rain },
            snow_chance: if snow > 100 { 25 } else { snow },
            storm_chance: if storm > 100 { 25 } else { storm },
        }
    }
}

/// C++ `WeatherData` (`Weather.h:71-75`): seasonal probabilities + optional script name per zone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WeatherZoneDataLikeCpp {
    pub zone_id: u32,
    pub seasons: [WeatherSeasonChancesLikeCpp; WEATHER_SEASONS_LIKE_CPP],
    pub script_name: String,
}

/// Global C++ weather configuration (`CONFIG_WEATHER` / `CONFIG_INTERVAL_CHANGEWEATHER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeatherRuntimeConfigLikeCpp {
    pub enabled: bool,
    pub change_interval_ms: u32,
}

impl Default for WeatherRuntimeConfigLikeCpp {
    fn default() -> Self {
        Self {
            enabled: true,
            change_interval_ms: DEFAULT_CHANGE_WEATHER_INTERVAL_MS_LIKE_CPP,
        }
    }
}

/// Pending weather broadcast emitted by `Map` for outer delivery outside `MapManager` lock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingZoneWeatherBroadcastLikeCpp {
    pub zone_id: u32,
    pub weather_state: u32,
    pub intensity: f32,
    pub abrupt: bool,
    /// `true` for dynamic `DefaultWeather` (destroys itself if 0 players occupy `zone_id`
    /// per `Weather.cpp:59-60, 219-220`), `false` for scripted `SetZoneWeather`.
    pub is_default_weather: bool,
}

#[derive(Default)]
struct WeatherMgrGlobalState {
    config: WeatherRuntimeConfigLikeCpp,
    zones: HashMap<u32, WeatherZoneDataLikeCpp>,
}

fn weather_mgr_global() -> &'static RwLock<WeatherMgrGlobalState> {
    static STORE: OnceLock<RwLock<WeatherMgrGlobalState>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(WeatherMgrGlobalState::default()))
}

/// Install the `world.game_weather` zone probability table (`WeatherMgr::LoadWeatherData`).
pub fn install_global_weather_data_like_cpp(
    rows: impl IntoIterator<Item = WeatherZoneDataLikeCpp>,
) -> usize {
    let mut map = HashMap::new();
    for mut row in rows {
        for s in &mut row.seasons {
            *s = WeatherSeasonChancesLikeCpp::sanitized_like_cpp(
                s.rain_chance,
                s.snow_chance,
                s.storm_chance,
            );
        }
        map.insert(row.zone_id, row);
    }
    let count = map.len();
    if let Ok(mut guard) = weather_mgr_global().write() {
        guard.zones = map;
    }
    count
}

/// Upsert one zone's weather probabilities without wiping unrelated zones (useful for tests).
pub fn upsert_global_weather_zone_like_cpp(mut row: WeatherZoneDataLikeCpp) {
    for s in &mut row.seasons {
        *s = WeatherSeasonChancesLikeCpp::sanitized_like_cpp(
            s.rain_chance,
            s.snow_chance,
            s.storm_chance,
        );
    }
    if let Ok(mut guard) = weather_mgr_global().write() {
        guard.zones.insert(row.zone_id, row);
    }
}

/// Remove one zone's weather probabilities (useful for test cleanup).
pub fn remove_global_weather_zone_like_cpp(zone_id: u32) {
    if let Ok(mut guard) = weather_mgr_global().write() {
        guard.zones.remove(&zone_id);
    }
}

/// Lookup `WeatherMgr::GetWeatherData(zoneId)` (`WeatherMgr.cpp:38-41`).
#[must_use]
pub fn global_weather_data_for_zone_like_cpp(zone_id: u32) -> Option<WeatherZoneDataLikeCpp> {
    weather_mgr_global()
        .read()
        .ok()
        .and_then(|guard| guard.zones.get(&zone_id).cloned())
}

/// Configure `ActivateWeather` and `ChangeWeatherInterval` (`World.cpp:840, 1228`).
pub fn set_global_weather_config_like_cpp(config: WeatherRuntimeConfigLikeCpp) {
    if let Ok(mut guard) = weather_mgr_global().write() {
        guard.config = WeatherRuntimeConfigLikeCpp {
            enabled: config.enabled,
            change_interval_ms: config.change_interval_ms.max(1_000),
        };
    }
}

/// Read current global weather configuration.
#[must_use]
pub fn global_weather_config_like_cpp() -> WeatherRuntimeConfigLikeCpp {
    weather_mgr_global()
        .read()
        .map(|guard| guard.config)
        .unwrap_or_default()
}

/// Exact C++ day-of-year seasonal index (`Weather.cpp:94-97`):
/// `season = ((tm_yday - 78 + 365) / 91) % 4` (`0=spring, 1=summer, 2=fall, 3=winter`).
#[must_use]
pub fn weather_season_for_unix_time_like_cpp(unix_secs: i64) -> usize {
    let days = unix_secs.div_euclid(86_400);
    let yday = civil_day_of_year_from_unix_days(days);
    (((yday - 78 + 365).rem_euclid(365 * 4)) / 91).rem_euclid(4) as usize
}

/// Howard Hinnant's civil-from-days algorithm to compute 0-based `tm_yday` (`0..=365`).
fn civil_day_of_year_from_unix_days(unix_days: i64) -> i32 {
    let z = unix_days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let doy_mar = (doe - (365 * yoe + yoe / 4 - yoe / 100)) as i32; // [0, 365] starting Mar 1
    let year_mar = yoe as i64 + era * 400;
    let year = if doy_mar >= 306 {
        year_mar + 1
    } else {
        year_mar
    };
    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let feb_days = if is_leap { 29 } else { 28 };
    if doy_mar >= 306 {
        // Jan 1 .. Feb 28/29
        doy_mar - 306
    } else {
        // Mar 1 .. Dec 31
        doy_mar + 31 + feb_days
    }
}

/// Exact C++ `Weather::GetWeatherState()` (`Weather.cpp:285-321`).
#[must_use]
pub fn weather_state_for_type_and_intensity_like_cpp(
    weather_type: WeatherTypeLikeCpp,
    intensity: f32,
) -> u32 {
    if intensity < 0.27_f32 {
        return WEATHER_STATE_FINE_LIKE_CPP;
    }
    match weather_type {
        WeatherTypeLikeCpp::Rain => {
            if intensity < 0.40_f32 {
                WEATHER_STATE_LIGHT_RAIN_LIKE_CPP
            } else if intensity < 0.70_f32 {
                WEATHER_STATE_MEDIUM_RAIN_LIKE_CPP
            } else {
                WEATHER_STATE_HEAVY_RAIN_LIKE_CPP
            }
        }
        WeatherTypeLikeCpp::Snow => {
            if intensity < 0.40_f32 {
                WEATHER_STATE_LIGHT_SNOW_LIKE_CPP
            } else if intensity < 0.70_f32 {
                WEATHER_STATE_MEDIUM_SNOW_LIKE_CPP
            } else {
                WEATHER_STATE_HEAVY_SNOW_LIKE_CPP
            }
        }
        WeatherTypeLikeCpp::Storm => {
            if intensity < 0.40_f32 {
                WEATHER_STATE_LIGHT_SANDSTORM_LIKE_CPP
            } else if intensity < 0.70_f32 {
                WEATHER_STATE_MEDIUM_SANDSTORM_LIKE_CPP
            } else {
                WEATHER_STATE_HEAVY_SANDSTORM_LIKE_CPP
            }
        }
        WeatherTypeLikeCpp::BlackRain => WEATHER_STATE_BLACKRAIN_LIKE_CPP,
        WeatherTypeLikeCpp::Thunders => WEATHER_STATE_THUNDERS_LIKE_CPP,
        WeatherTypeLikeCpp::Fine => WEATHER_STATE_FINE_LIKE_CPP,
    }
}

/// Exact C++ `Weather::UpdateWeather()` intensity clamping (`Weather.cpp:209-212`).
#[must_use]
pub fn clamp_weather_intensity_like_cpp(intensity: f32) -> f32 {
    if !intensity.is_finite() || intensity < 0.0_f32 {
        0.0001_f32
    } else if intensity >= 1.0_f32 {
        0.9999_f32
    } else {
        intensity
    }
}

/// Live C++ `Weather` instance owned by `ZoneDynamicInfo::DefaultWeather` (`Weather.cpp:32-321`).
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneWeatherStateMachineLikeCpp {
    pub zone_id: u32,
    pub weather_type: WeatherTypeLikeCpp,
    pub intensity: f32,
    pub change_timer_ms: u32,
    pub change_interval_ms: u32,
    pub chances: WeatherZoneDataLikeCpp,
    pub pending_broadcast: Option<(u32, f32)>,
}

impl ZoneWeatherStateMachineLikeCpp {
    #[must_use]
    pub fn new_like_cpp(
        zone_id: u32,
        chances: WeatherZoneDataLikeCpp,
        change_interval_ms: u32,
    ) -> Self {
        Self {
            zone_id,
            weather_type: WeatherTypeLikeCpp::Fine,
            intensity: 0.0,
            change_timer_ms: 0,
            change_interval_ms: change_interval_ms.max(1_000),
            chances,
            pending_broadcast: None,
        }
    }

    #[must_use]
    pub fn weather_state_like_cpp(&self) -> u32 {
        weather_state_for_type_and_intensity_like_cpp(self.weather_type, self.intensity)
    }

    /// C++ `Weather::SetWeather(type, intensity)` (`Weather.cpp:274-282`).
    pub fn set_weather_like_cpp(&mut self, weather_type: WeatherTypeLikeCpp, intensity: f32) {
        let clamped = clamp_weather_intensity_like_cpp(intensity);
        if self.weather_type == weather_type && (self.intensity - clamped).abs() < f32::EPSILON {
            return;
        }
        self.weather_type = weather_type;
        self.intensity = clamped;
        self.pending_broadcast = Some((self.weather_state_like_cpp(), self.intensity));
    }

    /// C++ `Weather::Update(diff)` (`Weather.cpp:44-66`): advances change timer and
    /// regenerates when elapsed, queueing a pending zone broadcast if state changed.
    pub fn update_like_cpp(&mut self, diff_ms: u32, unix_secs: i64) {
        self.change_timer_ms = self.change_timer_ms.saturating_add(diff_ms);
        if self.change_timer_ms >= self.change_interval_ms {
            self.change_timer_ms %= self.change_interval_ms;
            if self.regenerate_like_cpp(unix_secs) {
                self.intensity = clamp_weather_intensity_like_cpp(self.intensity);
                self.pending_broadcast = Some((self.weather_state_like_cpp(), self.intensity));
            }
        }
    }

    /// C++ `Weather::ReGenerate()` (`Weather.cpp:69-191`) using runtime RNG.
    pub fn regenerate_like_cpp(&mut self, unix_secs: i64) -> bool {
        let season = weather_season_for_unix_time_like_cpp(unix_secs);
        let u = urand_like_cpp(0, 99);
        let severe_roll = urand_like_cpp(0, 99);
        let type_roll = urand_like_cpp(1, 100);
        let intensity_norm = (urand_like_cpp(0, 9_999) as f32) / 10_000.0_f32;
        self.regenerate_with_rolls_like_cpp(season, u, severe_roll, type_roll, intensity_norm)
    }

    /// Deterministic C++ `Weather::ReGenerate()` (`Weather.cpp:69-191`) for exact parity testing.
    pub fn regenerate_with_rolls_like_cpp(
        &mut self,
        season: usize,
        u: u32,
        severe_roll: u32,
        type_roll: u32,
        intensity_norm: f32,
    ) -> bool {
        if u < 30 {
            return false;
        }
        let old_type = self.weather_type;
        let old_intensity = self.intensity;

        if u < 60 && self.intensity < 0.33333334_f32 {
            self.weather_type = WeatherTypeLikeCpp::Fine;
            self.intensity = 0.0_f32;
        }
        if u < 60 && self.weather_type != WeatherTypeLikeCpp::Fine {
            self.intensity -= 0.33333334_f32;
            return true;
        }
        if u < 90 && self.weather_type != WeatherTypeLikeCpp::Fine {
            self.intensity += 0.33333334_f32;
            return true;
        }
        if self.weather_type != WeatherTypeLikeCpp::Fine {
            if self.intensity < 0.33333334_f32 {
                self.intensity = 0.9999_f32;
                return true;
            }
            if self.intensity > 0.6666667_f32 && severe_roll < 50 {
                self.intensity -= 0.6666667_f32;
                return true;
            }
            self.weather_type = WeatherTypeLikeCpp::Fine;
            self.intensity = 0.0_f32;
        }

        let season_data = self.chances.seasons[season % WEATHER_SEASONS_LIKE_CPP];
        let chance1 = u32::from(season_data.rain_chance);
        let chance2 = chance1 + u32::from(season_data.snow_chance);
        let chance3 = chance2 + u32::from(season_data.storm_chance);

        if type_roll <= chance1 {
            self.weather_type = WeatherTypeLikeCpp::Rain;
        } else if type_roll <= chance2 {
            self.weather_type = WeatherTypeLikeCpp::Snow;
        } else if type_roll <= chance3 {
            self.weather_type = WeatherTypeLikeCpp::Storm;
        } else {
            self.weather_type = WeatherTypeLikeCpp::Fine;
        }

        let norm = intensity_norm.clamp(0.0, 0.9999);
        if self.weather_type == WeatherTypeLikeCpp::Fine {
            self.intensity = 0.0_f32;
        } else if u < 90 {
            self.intensity = norm * 0.3333_f32;
        } else if severe_roll < 50 {
            self.intensity = norm * 0.3333_f32 + 0.3334_f32;
        } else {
            self.intensity = norm * 0.3333_f32 + 0.6667_f32;
        }

        self.weather_type != old_type || (self.intensity - old_intensity).abs() > f32::EPSILON
    }
}

pub(crate) fn current_unix_secs_like_cpp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl<Terrain: crate::TerrainGridLoader, Lifecycle: crate::GridLifecycle>
    crate::Map<Terrain, Lifecycle>
{
    /// C++ `Map::GetOrGenerateZoneDefaultWeather(zoneId)` (`Map.cpp:3895-3910`):
    /// lazily initializes `ZoneDynamicInfo::DefaultWeather` from global `WeatherMgr`
    /// data when `ActivateWeather` is enabled, runs an initial `ReGenerate()`, and
    /// returns `(weather_state, intensity)`.
    pub fn get_or_generate_zone_default_weather_like_cpp(
        &mut self,
        zone_id: u32,
        unix_secs: i64,
    ) -> Option<(u32, f32)> {
        let cfg = global_weather_config_like_cpp();
        if !cfg.enabled {
            return None;
        }
        let chances = global_weather_data_for_zone_like_cpp(zone_id)?;
        let info = self.zone_dynamic_info_like_cpp.entry(zone_id).or_default();
        if info.default_weather.is_none() {
            let mut dw = crate::zone_dynamic_info::RepresentedZoneDefaultWeatherLikeCpp::with_zone_data_like_cpp(
                zone_id,
                chances,
                cfg.change_interval_ms,
            );
            if let Some(sm) = dw.state_machine.as_mut()
                && sm.regenerate_like_cpp(unix_secs)
            {
                sm.intensity = clamp_weather_intensity_like_cpp(sm.intensity);
                sm.pending_broadcast = Some((sm.weather_state_like_cpp(), sm.intensity));
            }
            info.default_weather = Some(dw);
        }
        info.default_weather
            .as_ref()
            .and_then(crate::zone_dynamic_info::RepresentedZoneDefaultWeatherLikeCpp::weather_state_and_intensity_like_cpp)
    }

    /// C++ `.wchange` (`cs_misc.cpp:1548-1556` -> `Weather::SetWeather`): ensures
    /// `DefaultWeather` exists for `zone_id` (returning `None` when no `game_weather`
    /// row exists for the zone) and updates its type and intensity.
    pub fn set_zone_default_weather_like_cpp(
        &mut self,
        zone_id: u32,
        weather_type: WeatherTypeLikeCpp,
        intensity: f32,
        unix_secs: i64,
    ) -> Option<(u32, f32)> {
        let _ = self.get_or_generate_zone_default_weather_like_cpp(zone_id, unix_secs)?;
        let dw = self
            .zone_dynamic_info_like_cpp
            .get_mut(&zone_id)?
            .default_weather
            .as_mut()?;
        let sm = dw.state_machine.as_mut()?;
        sm.set_weather_like_cpp(weather_type, intensity);
        Some((sm.weather_state_like_cpp(), sm.intensity))
    }

    /// C++ `Map::SendZoneWeather` / `Map::GetZoneWeather` precedence (`Map.cpp:3863-3876, 3912-3925`):
    /// 1) Scripted `ZoneDynamicInfo::WeatherId != 0` override;
    /// 2) Live `ZoneDynamicInfo::DefaultWeather`;
    /// 3) `WEATHER_STATE_FINE (0)` if the zone entry exists without either.
    #[must_use]
    pub fn effective_zone_weather_like_cpp(&self, zone_id: u32) -> Option<(u32, f32)> {
        let info = self.zone_dynamic_info_like_cpp.get(&zone_id)?;
        if info.weather_id != 0 {
            Some((info.weather_id, info.intensity))
        } else if let Some(pair) = info
            .default_weather
            .as_ref()
            .and_then(crate::zone_dynamic_info::RepresentedZoneDefaultWeatherLikeCpp::weather_state_and_intensity_like_cpp)
        {
            Some(pair)
        } else {
            Some((WEATHER_STATE_FINE_LIKE_CPP, 0.0))
        }
    }

    /// Drain pending dynamic and scripted weather broadcasts queued on this map so
    /// outer runtime can deliver `SMSG_WEATHER` strictly outside the `MapManager` lock.
    pub fn take_pending_weather_broadcasts_like_cpp(
        &mut self,
    ) -> Vec<PendingZoneWeatherBroadcastLikeCpp> {
        let mut out = Vec::new();
        for (&zone_id, info) in &mut self.zone_dynamic_info_like_cpp {
            if let Some((weather_state, intensity)) = info.pending_script_weather_broadcast.take() {
                out.push(PendingZoneWeatherBroadcastLikeCpp {
                    zone_id,
                    weather_state,
                    intensity,
                    abrupt: false,
                    is_default_weather: false,
                });
            }
            if let Some(dw) = info.default_weather.as_mut()
                && let Some(sm) = dw.state_machine.as_mut()
                && let Some((weather_state, intensity)) = sm.pending_broadcast.take()
                && info.weather_id == 0
            {
                out.push(PendingZoneWeatherBroadcastLikeCpp {
                    zone_id,
                    weather_state,
                    intensity,
                    abrupt: false,
                    is_default_weather: true,
                });
            }
        }
        out
    }

    /// C++ `Weather::Update` / `UpdateWeather` (`Weather.cpp:58-60, 219-220`): remove
    /// idle `DefaultWeather` when a transition finds 0 players in `zone_id`.
    pub fn remove_zone_default_weather_if_empty_like_cpp(&mut self, zone_id: u32) -> bool {
        let Some(info) = self.zone_dynamic_info_like_cpp.get_mut(&zone_id) else {
            return false;
        };
        if info.default_weather.is_some() {
            info.default_weather = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_sanitization_season_and_state_thresholds_match_cpp() {
        // Chances > 100 clamp to 25 (`WeatherMgr.cpp:76-92`).
        let c = WeatherSeasonChancesLikeCpp::sanitized_like_cpp(150, 100, 200);
        assert_eq!(c.rain_chance, 25);
        assert_eq!(c.snow_chance, 100);
        assert_eq!(c.storm_chance, 25);

        // Season calculation (`((yday - 78 + 365) / 91) % 4`):
        // 2025-01-15 (yday 14) -> winter (3); 2025-04-15 (yday 104) -> spring (0);
        // 2025-07-15 (yday 195) -> summer (1); 2025-10-15 (yday 287) -> fall (2).
        assert_eq!(weather_season_for_unix_time_like_cpp(1_736_899_200), 3);
        assert_eq!(weather_season_for_unix_time_like_cpp(1_744_675_200), 0);
        assert_eq!(weather_season_for_unix_time_like_cpp(1_752_537_600), 1);
        assert_eq!(weather_season_for_unix_time_like_cpp(1_760_486_400), 2);

        // `GetWeatherState` thresholds (`0.27 / 0.40 / 0.70`, `Weather.cpp:285-321`).
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Rain, 0.26),
            WEATHER_STATE_FINE_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Rain, 0.30),
            WEATHER_STATE_LIGHT_RAIN_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Rain, 0.55),
            WEATHER_STATE_MEDIUM_RAIN_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Rain, 0.85),
            WEATHER_STATE_HEAVY_RAIN_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Snow, 0.85),
            WEATHER_STATE_HEAVY_SNOW_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Storm, 0.55),
            WEATHER_STATE_MEDIUM_SANDSTORM_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::Thunders, 0.50),
            WEATHER_STATE_THUNDERS_LIKE_CPP
        );
        assert_eq!(
            weather_state_for_type_and_intensity_like_cpp(WeatherTypeLikeCpp::BlackRain, 0.50),
            WEATHER_STATE_BLACKRAIN_LIKE_CPP
        );
    }

    #[test]
    fn weather_markov_transitions_match_cpp_regenerate() {
        let zone = WeatherZoneDataLikeCpp {
            zone_id: 12,
            seasons: [
                WeatherSeasonChancesLikeCpp::sanitized_like_cpp(100, 0, 0),
                WeatherSeasonChancesLikeCpp::sanitized_like_cpp(0, 100, 0),
                WeatherSeasonChancesLikeCpp::sanitized_like_cpp(0, 0, 100),
                WeatherSeasonChancesLikeCpp::sanitized_like_cpp(0, 0, 0),
            ],
            script_name: String::new(),
        };
        let mut sm = ZoneWeatherStateMachineLikeCpp::new_like_cpp(12, zone, 600_000);

        // u < 30 -> no change.
        assert!(!sm.regenerate_with_rolls_like_cpp(0, 15, 0, 1, 0.5));
        assert_eq!(sm.weather_type, WeatherTypeLikeCpp::Fine);

        // Fine -> Rain (spring 100% rain) with u=50 (<90 -> light intensity).
        assert!(sm.regenerate_with_rolls_like_cpp(0, 50, 0, 10, 0.9));
        assert_eq!(sm.weather_type, WeatherTypeLikeCpp::Rain);
        assert_eq!(
            sm.weather_state_like_cpp(),
            WEATHER_STATE_LIGHT_RAIN_LIKE_CPP
        );

        // Worsen (u=70): intensity += 0.33333334 -> medium rain.
        assert!(sm.regenerate_with_rolls_like_cpp(0, 70, 0, 50, 0.5));
        assert_eq!(
            sm.weather_state_like_cpp(),
            WEATHER_STATE_MEDIUM_RAIN_LIKE_CPP
        );

        // Radical change from light (<0.3333) -> heavy 0.9999.
        sm.intensity = 0.28;
        assert!(sm.regenerate_with_rolls_like_cpp(0, 95, 0, 50, 0.5));
        assert!((sm.intensity - 0.9999).abs() < 1e-4);
        assert_eq!(
            sm.weather_state_like_cpp(),
            WEATHER_STATE_HEAVY_RAIN_LIKE_CPP
        );

        // Radical change from heavy (>0.6667) with severe_roll < 50 -> drops by 0.6667.
        assert!(sm.regenerate_with_rolls_like_cpp(0, 95, 10, 50, 0.5));
        assert_eq!(
            sm.weather_state_like_cpp(),
            WEATHER_STATE_LIGHT_RAIN_LIKE_CPP
        );
    }
}
