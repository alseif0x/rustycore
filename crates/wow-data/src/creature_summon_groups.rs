// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ `ObjectMgr::LoadTempSummons` (`ObjectMgr.cpp:2050-2135`) store for
//! `world.creature_summon_groups` (`ObjectMgr.h:65-70`, `L7` / `#48`).

use std::collections::HashMap;

/// C++ `SummonerType::SUMMONER_TYPE_CREATURE` (`ObjectMgr.h:67`).
pub const SUMMONER_TYPE_CREATURE_LIKE_CPP: u8 = 0;
/// C++ `SummonerType::SUMMONER_TYPE_GAMEOBJECT` (`ObjectMgr.h:68`).
pub const SUMMONER_TYPE_GAMEOBJECT_LIKE_CPP: u8 = 1;
/// C++ `SummonerType::SUMMONER_TYPE_MAP` (`ObjectMgr.h:69`).
pub const SUMMONER_TYPE_MAP_LIKE_CPP: u8 = 2;
/// C++ `TempSummonType::TEMPSUMMON_MANUAL_DESPAWN` (`ObjectDefines.h:70`).
pub const TEMPSUMMON_MANUAL_DESPAWN_LIKE_CPP: u8 = 8;

/// Raw decoded row from `world.creature_summon_groups`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreatureSummonGroupRowLikeCpp {
    pub summoner_id: u32,
    pub summoner_type: u8,
    pub group_id: u8,
    pub entry: u32,
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub orientation: f32,
    pub summon_type: u8,
    pub summon_time_ms: u32,
}

/// Validated C++ `TempSummonData` entry stored under `(summoner_id, summoner_type, group_id)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempSummonDataLikeCpp {
    pub entry: u32,
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub orientation: f32,
    pub summon_type: u8,
    pub summon_time_ms: u32,
}

/// Indexed store backing C++ `ObjectMgr::GetSummonGroup` (`ObjectMgr.cpp:2050-2135`).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct CreatureSummonGroupStoreLikeCpp {
    groups: HashMap<(u32, u8, u8), Vec<TempSummonDataLikeCpp>>,
}

impl CreatureSummonGroupStoreLikeCpp {
    /// Validate and index `creature_summon_groups` rows matching `ObjectMgr::LoadTempSummons`.
    #[must_use]
    pub fn from_rows_like_cpp(
        rows: impl IntoIterator<Item = CreatureSummonGroupRowLikeCpp>,
        has_creature_template: impl Fn(u32) -> bool,
        has_gameobject_template: impl Fn(u32) -> bool,
        has_map: impl Fn(u32) -> bool,
    ) -> Self {
        let mut groups: HashMap<(u32, u8, u8), Vec<TempSummonDataLikeCpp>> = HashMap::new();
        for row in rows {
            let summoner_ok = match row.summoner_type {
                SUMMONER_TYPE_CREATURE_LIKE_CPP => has_creature_template(row.summoner_id),
                SUMMONER_TYPE_GAMEOBJECT_LIKE_CPP => has_gameobject_template(row.summoner_id),
                SUMMONER_TYPE_MAP_LIKE_CPP => has_map(row.summoner_id),
                _ => false,
            };
            if !summoner_ok
                || !has_creature_template(row.entry)
                || row.summon_type > TEMPSUMMON_MANUAL_DESPAWN_LIKE_CPP
            {
                continue;
            }
            groups
                .entry((row.summoner_id, row.summoner_type, row.group_id))
                .or_default()
                .push(TempSummonDataLikeCpp {
                    entry: row.entry,
                    position_x: row.position_x,
                    position_y: row.position_y,
                    position_z: row.position_z,
                    orientation: row.orientation,
                    summon_type: row.summon_type,
                    summon_time_ms: row.summon_time_ms,
                });
        }
        Self { groups }
    }

    /// C++ `ObjectMgr::GetSummonGroup`.
    #[must_use]
    pub fn get_summon_group_like_cpp(
        &self,
        summoner_id: u32,
        summoner_type: u8,
        group_id: u8,
    ) -> Option<&[TempSummonDataLikeCpp]> {
        self.groups
            .get(&(summoner_id, summoner_type, group_id))
            .map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_rows_validates_summoner_entry_and_temp_summon_type() {
        let mk = |sid, st, g, entry, ty| CreatureSummonGroupRowLikeCpp {
            summoner_id: sid,
            summoner_type: st,
            group_id: g,
            entry,
            position_x: 1.0,
            position_y: 2.0,
            position_z: 3.0,
            orientation: 0.5,
            summon_type: ty,
            summon_time_ms: 4_000,
        };
        let store = CreatureSummonGroupStoreLikeCpp::from_rows_like_cpp(
            [
                mk(10, 0, 1, 20, 8),
                mk(99, 0, 1, 20, 1), // unknown creature summoner
                mk(10, 1, 1, 20, 1), // valid GO summoner
                mk(10, 2, 1, 20, 1), // valid map summoner
                mk(10, 3, 1, 20, 1), // invalid summoner_type
                mk(10, 0, 1, 99, 1), // unknown creature entry
                mk(10, 0, 1, 20, 9), // summon_type > TEMPSUMMON_MANUAL_DESPAWN
            ],
            |id| id == 10 || id == 20,
            |id| id == 10,
            |id| id == 10,
        );
        assert_eq!(
            store.get_summon_group_like_cpp(10, 0, 1).map(<[_]>::len),
            Some(1)
        );
        assert_eq!(
            store.get_summon_group_like_cpp(10, 1, 1).map(<[_]>::len),
            Some(1)
        );
        assert_eq!(
            store.get_summon_group_like_cpp(10, 2, 1).map(<[_]>::len),
            Some(1)
        );
        assert!(store.get_summon_group_like_cpp(99, 0, 1).is_none());
        assert!(store.get_summon_group_like_cpp(10, 3, 1).is_none());
    }
}
