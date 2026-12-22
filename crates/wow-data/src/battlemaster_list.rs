// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Minimal `BattlemasterList.db2` store for GameEvent holiday world-state lookup.
//!
//! C++ anchors:
//! - `GameEventMgr.cpp:1501-1507` uses `BattlemasterListEntry::HolidayWorldState`.
//! - `BattlegroundMgr.cpp:529-566` validates battleground queues from
//!   `BattlemasterListEntry::InstanceType` and queue metadata.
//! - `BattlegroundMgr.cpp:677-690` maps weekend holidays to `BattlegroundTypeId`.
//! - `DB2Structure.h:484-503` and `DB2LoadInfo.h:705-714` place
//!   `InstanceType`, `HolidayWorldState`, and `Flags` in `BattlemasterListEntry`.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use tracing::info;

use crate::wdc4::Wdc4Reader;

pub const HOLIDAY_NONE_LIKE_CPP: u32 = 0;
pub const HOLIDAY_CALL_TO_ARMS_BG_LIKE_CPP: u32 = 435;
pub const HOLIDAY_CALL_TO_ARMS_TP_LIKE_CPP: u32 = 436;
pub const HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP: u32 = 490;
pub const HOLIDAY_CALL_TO_ARMS_AB_LIKE_CPP: u32 = 491;
pub const HOLIDAY_CALL_TO_ARMS_ES_LIKE_CPP: u32 = 492;
pub const HOLIDAY_CALL_TO_ARMS_IC_LIKE_CPP: u32 = 493;
pub const HOLIDAY_CALL_TO_ARMS_SA_LIKE_CPP: u32 = 495;
pub const HOLIDAY_CALL_TO_ARMS_WG_LIKE_CPP: u32 = 499;

pub const BATTLEGROUND_TYPE_NONE_LIKE_CPP: u32 = 0;
pub const BATTLEGROUND_AV_LIKE_CPP: u32 = 1;
pub const BATTLEGROUND_WS_LIKE_CPP: u32 = 2;
pub const BATTLEGROUND_AB_LIKE_CPP: u32 = 3;
pub const BATTLEGROUND_AA_LIKE_CPP: u32 = 6;
pub const BATTLEGROUND_EY_LIKE_CPP: u32 = 7;
pub const BATTLEGROUND_SA_LIKE_CPP: u32 = 9;
pub const BATTLEGROUND_IC_LIKE_CPP: u32 = 30;
pub const BATTLEGROUND_RB_LIKE_CPP: u32 = 32;
pub const BATTLEGROUND_TP_LIKE_CPP: u32 = 108;
pub const BATTLEGROUND_BFG_LIKE_CPP: u32 = 120;

pub const MAP_BATTLEGROUND_LIKE_CPP: i8 = 3;
pub const MAP_ARENA_LIKE_CPP: i8 = 4;
pub const BATTLEMASTER_LIST_FLAG_INTERNAL_ONLY_LIKE_CPP: i8 = 0x01;

// Real 3.4.3.54261 `BattlemasterList.db2` (WDC4, 17 inline fields; `ID` is in the
// external ID table, fields 0..=3 are localized strings, and field 16 is a
// `PalletArray` of 16 `i16` MapIDs; see `DB2Structure.h:484-506`).
const BATTLEMASTER_LIST_INSTANCE_TYPE_FIELD_LIKE_CPP: usize = 4;
const BATTLEMASTER_LIST_MIN_LEVEL_FIELD_LIKE_CPP: usize = 5;
const BATTLEMASTER_LIST_MAX_LEVEL_FIELD_LIKE_CPP: usize = 6;
const BATTLEMASTER_LIST_MIN_PLAYERS_FIELD_LIKE_CPP: usize = 8;
const BATTLEMASTER_LIST_MAX_PLAYERS_FIELD_LIKE_CPP: usize = 9;
const BATTLEMASTER_LIST_HOLIDAY_WORLD_STATE_FIELD_LIKE_CPP: usize = 12;
const BATTLEMASTER_LIST_FLAGS_FIELD_LIKE_CPP: usize = 13;
const BATTLEMASTER_LIST_MAP_ID_ARRAY_FIELD_LIKE_CPP: usize = 16;
const BATTLEMASTER_LIST_MAP_ID_COUNT_LIKE_CPP: usize = 16;

/// Extended queue metadata stored beside [`BattlemasterListEntry`] so callers
/// constructing test entries need not supply every DB2 column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlemasterListQueueMetaLikeCpp {
    pub min_level: u8,
    pub max_level: u8,
    pub min_players: u8,
    pub max_players: u32,
    pub map_ids: Vec<u32>,
}

/// Canonical WotLK 3.4.3 fallback queue metadata when DB2 side columns were not loaded.
#[must_use]
pub fn default_battlemaster_queue_meta_like_cpp(id: u32) -> BattlemasterListQueueMetaLikeCpp {
    match id {
        BATTLEGROUND_AV_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 51,
            max_level: 80,
            min_players: 20,
            max_players: 40,
            map_ids: vec![30],
        },
        BATTLEGROUND_WS_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 10,
            max_level: 80,
            min_players: 5,
            max_players: 10,
            map_ids: vec![489],
        },
        BATTLEGROUND_AB_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 20,
            max_level: 80,
            min_players: 8,
            max_players: 15,
            map_ids: vec![529],
        },
        BATTLEGROUND_AA_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 70,
            max_level: 80,
            min_players: 2,
            max_players: 5,
            map_ids: vec![559, 562, 572, 617, 618],
        },
        BATTLEGROUND_EY_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 61,
            max_level: 80,
            min_players: 8,
            max_players: 15,
            map_ids: vec![566],
        },
        BATTLEGROUND_SA_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 71,
            max_level: 80,
            min_players: 8,
            max_players: 15,
            map_ids: vec![607],
        },
        BATTLEGROUND_IC_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 71,
            max_level: 80,
            min_players: 20,
            max_players: 40,
            map_ids: vec![628],
        },
        BATTLEGROUND_RB_LIKE_CPP => BattlemasterListQueueMetaLikeCpp {
            min_level: 10,
            max_level: 80,
            min_players: 5,
            max_players: 10,
            map_ids: vec![489, 529, 30, 566, 607, 628],
        },
        _ => BattlemasterListQueueMetaLikeCpp {
            min_level: 10,
            max_level: 80,
            min_players: 5,
            max_players: 10,
            map_ids: Vec::new(),
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlemasterListEntry {
    pub id: u32,
    pub instance_type: i8,
    pub holiday_world_state: i16,
    pub flags: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolidayWorldStateLookupLikeCpp {
    HolidayNone,
    HolidayNotWeekendBattleground {
        holiday_id: u32,
    },
    BattlemasterListMissing {
        holiday_id: u32,
        battleground_type_id: u32,
    },
    HolidayWorldStateZero {
        holiday_id: u32,
        battleground_type_id: u32,
    },
    SetValueRepresented {
        holiday_id: u32,
        battleground_type_id: u32,
        world_state_id: i16,
    },
}

#[derive(Debug, Clone, Default)]
pub struct BattlemasterListStore {
    entries: HashMap<u32, BattlemasterListEntry>,
    queue_meta: HashMap<u32, BattlemasterListQueueMetaLikeCpp>,
    /// C++ `BattlegroundMgr::mBattleMastersMap` (`battlemaster_entry`: creature entry -> bg_template).
    npc_entries: HashMap<u32, u32>,
}

static GLOBAL_LIVE_BATTLEMASTER_LIST_STORE: std::sync::OnceLock<
    std::sync::Arc<BattlemasterListStore>,
> = std::sync::OnceLock::new();

impl BattlemasterListStore {
    /// Register the process-wide hydrated `BattlemasterListStore` at `world-server` startup so
    /// gossip battlemaster menus resolve `sBattlegroundMgr->GetBattleMasterBG` without duplicating
    /// session catalog handles.
    pub fn install_global_live_store_like_cpp(store: std::sync::Arc<Self>) -> std::sync::Arc<Self> {
        let _ = GLOBAL_LIVE_BATTLEMASTER_LIST_STORE.set(std::sync::Arc::clone(&store));
        store
    }

    #[must_use]
    pub fn global_live_store_like_cpp() -> Option<std::sync::Arc<Self>> {
        GLOBAL_LIVE_BATTLEMASTER_LIST_STORE
            .get()
            .map(std::sync::Arc::clone)
    }
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        let filename = "BattlemasterList.db2";
        let path = Path::new(data_dir).join("dbc").join(locale).join(filename);
        let reader = Wdc4Reader::open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let mut entries = HashMap::with_capacity(reader.total_count());
        let mut queue_meta = HashMap::with_capacity(reader.total_count());
        for (id, record_idx) in reader.iter_records() {
            entries.insert(
                id,
                BattlemasterListEntry {
                    id,
                    instance_type: reader
                        .get_field_i8(record_idx, BATTLEMASTER_LIST_INSTANCE_TYPE_FIELD_LIKE_CPP),
                    holiday_world_state: reader.get_field_i16(
                        record_idx,
                        BATTLEMASTER_LIST_HOLIDAY_WORLD_STATE_FIELD_LIKE_CPP,
                    ),
                    flags: reader.get_field_i8(record_idx, BATTLEMASTER_LIST_FLAGS_FIELD_LIKE_CPP),
                },
            );
            let min_level = reader
                .get_field_i8(record_idx, BATTLEMASTER_LIST_MIN_LEVEL_FIELD_LIKE_CPP)
                .max(0) as u8;
            let max_level = reader
                .get_field_i8(record_idx, BATTLEMASTER_LIST_MAX_LEVEL_FIELD_LIKE_CPP)
                .max(0) as u8;
            let min_players = reader
                .get_field_i8(record_idx, BATTLEMASTER_LIST_MIN_PLAYERS_FIELD_LIKE_CPP)
                .max(0) as u8;
            let max_players = reader
                .get_field_i32(record_idx, BATTLEMASTER_LIST_MAX_PLAYERS_FIELD_LIKE_CPP)
                .max(0) as u32;
            let mut map_ids = Vec::new();
            for offset in 0..BATTLEMASTER_LIST_MAP_ID_COUNT_LIKE_CPP {
                let raw_map = reader.get_array_i16(
                    record_idx,
                    BATTLEMASTER_LIST_MAP_ID_ARRAY_FIELD_LIKE_CPP,
                    offset,
                );
                if raw_map >= 0 {
                    map_ids.push(raw_map as u32);
                }
            }
            let defaults = default_battlemaster_queue_meta_like_cpp(id);
            queue_meta.insert(
                id,
                BattlemasterListQueueMetaLikeCpp {
                    min_level: if min_level > 0 {
                        min_level
                    } else {
                        defaults.min_level
                    },
                    max_level: if max_level > 0 {
                        max_level
                    } else {
                        defaults.max_level
                    },
                    min_players: if min_players > 0 {
                        min_players
                    } else {
                        defaults.min_players
                    },
                    max_players: if max_players > 0 {
                        max_players
                    } else {
                        defaults.max_players
                    },
                    map_ids: if map_ids.is_empty() {
                        defaults.map_ids
                    } else {
                        map_ids
                    },
                },
            );
        }

        info!("Loaded {} rows from {}", entries.len(), path.display());
        Ok(Self {
            entries,
            queue_meta,
            npc_entries: HashMap::new(),
        })
    }

    pub fn from_entries(entries: impl IntoIterator<Item = BattlemasterListEntry>) -> Self {
        Self {
            entries: entries.into_iter().map(|entry| (entry.id, entry)).collect(),
            queue_meta: HashMap::new(),
            npc_entries: HashMap::new(),
        }
    }

    /// Record one `battlemaster_entry` (`creature_entry -> bg_template`) mapping.
    pub fn insert_battlemaster_npc_entry_like_cpp(
        &mut self,
        creature_entry: u32,
        bg_template: u32,
    ) {
        self.npc_entries.insert(creature_entry, bg_template);
    }

    /// Replace all `battlemaster_entry` (`creature_entry -> bg_template`) mappings.
    pub fn set_battlemaster_npc_entries_like_cpp(&mut self, entries: HashMap<u32, u32>) {
        self.npc_entries = entries;
    }

    /// C++ `BattlegroundMgr::GetBattleMasterBG(uint32 entry)` (`BattlegroundMgr.h:168`).
    /// Returns `BATTLEGROUND_TYPE_NONE_LIKE_CPP` (`0`) when `creature_entry` is not mapped.
    #[must_use]
    pub fn battlemaster_bg_for_entry_like_cpp(&self, creature_entry: u32) -> u32 {
        self.npc_entries
            .get(&creature_entry)
            .copied()
            .unwrap_or(BATTLEGROUND_TYPE_NONE_LIKE_CPP)
    }

    /// Resolve DB2 queue metadata (`MinLevel`, `MaxLevel`, `MinPlayers`, `MaxPlayers`, `MapIDs`),
    /// falling back to canonical WotLK 3.4.3 defaults when side columns were not loaded.
    #[must_use]
    pub fn queue_meta_for_like_cpp(&self, id: u32) -> BattlemasterListQueueMetaLikeCpp {
        self.queue_meta
            .get(&id)
            .cloned()
            .unwrap_or_else(|| default_battlemaster_queue_meta_like_cpp(id))
    }

    pub fn get(&self, id: u32) -> Option<&BattlemasterListEntry> {
        self.entries.get(&id)
    }

    pub fn is_internal_only_like_cpp(&self, id: u32) -> bool {
        self.get(id)
            .map(|entry| (entry.flags & BATTLEMASTER_LIST_FLAG_INTERNAL_ONLY_LIKE_CPP) != 0)
            .unwrap_or(false)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn holiday_world_state_for_weekend_holiday_like_cpp(
        &self,
        holiday_id: u32,
    ) -> HolidayWorldStateLookupLikeCpp {
        if holiday_id == HOLIDAY_NONE_LIKE_CPP {
            return HolidayWorldStateLookupLikeCpp::HolidayNone;
        }

        let battleground_type_id = weekend_holiday_id_to_bg_type_like_cpp(holiday_id);
        if battleground_type_id == BATTLEGROUND_TYPE_NONE_LIKE_CPP {
            return HolidayWorldStateLookupLikeCpp::HolidayNotWeekendBattleground { holiday_id };
        }

        let Some(entry) = self.get(battleground_type_id) else {
            return HolidayWorldStateLookupLikeCpp::BattlemasterListMissing {
                holiday_id,
                battleground_type_id,
            };
        };

        if entry.holiday_world_state == 0 {
            return HolidayWorldStateLookupLikeCpp::HolidayWorldStateZero {
                holiday_id,
                battleground_type_id,
            };
        }

        HolidayWorldStateLookupLikeCpp::SetValueRepresented {
            holiday_id,
            battleground_type_id,
            world_state_id: entry.holiday_world_state,
        }
    }
}

pub fn weekend_holiday_id_to_bg_type_like_cpp(holiday_id: u32) -> u32 {
    match holiday_id {
        HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP => BATTLEGROUND_AV_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_ES_LIKE_CPP => BATTLEGROUND_EY_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_WG_LIKE_CPP => BATTLEGROUND_WS_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_SA_LIKE_CPP => BATTLEGROUND_SA_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_AB_LIKE_CPP => BATTLEGROUND_AB_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_IC_LIKE_CPP => BATTLEGROUND_IC_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_TP_LIKE_CPP => BATTLEGROUND_TP_LIKE_CPP,
        HOLIDAY_CALL_TO_ARMS_BG_LIKE_CPP => BATTLEGROUND_BFG_LIKE_CPP,
        _ => BATTLEGROUND_TYPE_NONE_LIKE_CPP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekend_holiday_id_to_bg_type_matches_cpp_mapping() {
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP),
            BATTLEGROUND_AV_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_ES_LIKE_CPP),
            BATTLEGROUND_EY_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_WG_LIKE_CPP),
            BATTLEGROUND_WS_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_SA_LIKE_CPP),
            BATTLEGROUND_SA_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_AB_LIKE_CPP),
            BATTLEGROUND_AB_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_IC_LIKE_CPP),
            BATTLEGROUND_IC_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_TP_LIKE_CPP),
            BATTLEGROUND_TP_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(HOLIDAY_CALL_TO_ARMS_BG_LIKE_CPP),
            BATTLEGROUND_BFG_LIKE_CPP
        );
        assert_eq!(
            weekend_holiday_id_to_bg_type_like_cpp(283),
            BATTLEGROUND_TYPE_NONE_LIKE_CPP
        );
    }

    #[test]
    fn nonzero_holiday_world_state_returns_represented_set_value() {
        let store = BattlemasterListStore::from_entries([BattlemasterListEntry {
            id: BATTLEGROUND_AV_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 1234,
            flags: 0,
        }]);

        assert_eq!(
            store
                .holiday_world_state_for_weekend_holiday_like_cpp(HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP),
            HolidayWorldStateLookupLikeCpp::SetValueRepresented {
                holiday_id: HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP,
                battleground_type_id: BATTLEGROUND_AV_LIKE_CPP,
                world_state_id: 1234,
            }
        );
    }

    #[test]
    fn missing_battlemaster_row_returns_explicit_skip() {
        let store = BattlemasterListStore::from_entries([]);

        assert_eq!(
            store
                .holiday_world_state_for_weekend_holiday_like_cpp(HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP),
            HolidayWorldStateLookupLikeCpp::BattlemasterListMissing {
                holiday_id: HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP,
                battleground_type_id: BATTLEGROUND_AV_LIKE_CPP,
            }
        );
    }

    #[test]
    fn zero_holiday_world_state_returns_no_set_value_skip() {
        let store = BattlemasterListStore::from_entries([BattlemasterListEntry {
            id: BATTLEGROUND_AB_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        }]);

        assert_eq!(
            store
                .holiday_world_state_for_weekend_holiday_like_cpp(HOLIDAY_CALL_TO_ARMS_AB_LIKE_CPP),
            HolidayWorldStateLookupLikeCpp::HolidayWorldStateZero {
                holiday_id: HOLIDAY_CALL_TO_ARMS_AB_LIKE_CPP,
                battleground_type_id: BATTLEGROUND_AB_LIKE_CPP,
            }
        );
    }

    #[test]
    fn non_weekend_holiday_returns_explicit_skip() {
        let store = BattlemasterListStore::from_entries([BattlemasterListEntry {
            id: BATTLEGROUND_AV_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 1234,
            flags: 0,
        }]);

        assert_eq!(
            store.holiday_world_state_for_weekend_holiday_like_cpp(283),
            HolidayWorldStateLookupLikeCpp::HolidayNotWeekendBattleground { holiday_id: 283 }
        );
    }

    #[test]
    fn real_343_battlemaster_list_db2_loads_expected_fields_when_present() {
        let data_dir = "/home/server/woltk-server-core/Data";
        if !Path::new(data_dir)
            .join("dbc/enUS/BattlemasterList.db2")
            .exists()
        {
            return;
        }
        let store = BattlemasterListStore::load(data_dir, "enUS")
            .expect("real 3.4.3 BattlemasterList.db2 must load without field-index panic");
        assert!(store.len() >= 10, "expected >=10 rows, got {}", store.len());
        let av = store.get(BATTLEGROUND_AV_LIKE_CPP).expect("AV row");
        assert_eq!(av.instance_type, MAP_BATTLEGROUND_LIKE_CPP);
        assert!(
            av.holiday_world_state > 0,
            "AV should carry HolidayWorldState"
        );
        let av_meta = store.queue_meta_for_like_cpp(BATTLEGROUND_AV_LIKE_CPP);
        assert!(
            av_meta.map_ids.contains(&30),
            "AV map_ids={:?}",
            av_meta.map_ids
        );
        let ws = store.get(BATTLEGROUND_WS_LIKE_CPP).expect("WSG row");
        assert_eq!(ws.instance_type, MAP_BATTLEGROUND_LIKE_CPP);
        let ws_meta = store.queue_meta_for_like_cpp(BATTLEGROUND_WS_LIKE_CPP);
        assert_eq!(ws_meta.min_level, 10);
        assert_eq!(ws_meta.max_level, 80);
        assert!(
            ws_meta.map_ids.contains(&489),
            "WSG map_ids={:?}",
            ws_meta.map_ids
        );
    }
}
