// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Map-owned represented subset of C++ `ZoneDynamicInfo` (`Map.h`, `Map.cpp:72-73, 3912-3962`).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentedZoneDefaultWeatherLikeCpp {
    update_call_diffs_ms: Vec<u32>,
    next_update_returns_alive: bool,
}

impl Default for RepresentedZoneDefaultWeatherLikeCpp {
    fn default() -> Self {
        Self {
            update_call_diffs_ms: Vec::new(),
            next_update_returns_alive: true,
        }
    }
}

impl RepresentedZoneDefaultWeatherLikeCpp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update_call_diffs_ms(&self) -> &[u32] {
        &self.update_call_diffs_ms
    }

    pub const fn next_update_returns_alive(&self) -> bool {
        self.next_update_returns_alive
    }

    pub fn set_next_update_returns_alive(&mut self, alive: bool) {
        self.next_update_returns_alive = alive;
    }

    pub(crate) fn update_like_cpp(&mut self, diff_ms: u32) -> bool {
        self.update_call_diffs_ms.push(diff_ms);
        let alive = self.next_update_returns_alive;
        self.next_update_returns_alive = true;
        alive
    }
}

/// C++ `ZoneDynamicInfo::LightOverride` (`Map.h`, `Map.cpp:3946-3962`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedLightOverrideLikeCpp {
    pub area_light_id: u32,
    pub override_light_id: u32,
    pub transition_milliseconds: u32,
}

/// Represented durable subset of C++ `ZoneDynamicInfo` (`Map.cpp:72-73`).
///
/// `DefaultWeather` is map-owned and optional like the C++ unique pointer. This
/// does not represent WeatherMgr creation, DB weather data, player counts,
/// packet fanout, script callbacks, regeneration, or zone messaging.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RepresentedZoneDynamicInfoLikeCpp {
    pub default_weather: Option<RepresentedZoneDefaultWeatherLikeCpp>,
    pub weather_id: u32,
    pub intensity: f32,
    pub light_overrides: Vec<RepresentedLightOverrideLikeCpp>,
}

impl RepresentedZoneDynamicInfoLikeCpp {
    /// C++ `Map::SetZoneOverrideLight` state update (`Map.cpp:3949-3962`):
    /// replaces any existing override for `area_light_id`, inserting a new entry
    /// only when `override_light_id != 0`.
    pub fn set_light_override_like_cpp(
        &mut self,
        area_light_id: u32,
        override_light_id: u32,
        transition_milliseconds: u32,
    ) {
        self.light_overrides
            .retain(|entry| entry.area_light_id != area_light_id);
        if override_light_id != 0 {
            self.light_overrides.push(RepresentedLightOverrideLikeCpp {
                area_light_id,
                override_light_id,
                transition_milliseconds,
            });
        }
    }
}
