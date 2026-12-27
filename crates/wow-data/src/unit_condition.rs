// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 `UnitCondition.db2` store and global runtime cache (`DB2Structure.h:4343-4354`,
//! `DB2LoadInfo.h:6096-6126`, `DB2Metadata.h:11386-11397`, Wave P2.229 / `#48`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};

use anyhow::{Context, Result};

use crate::Db2HotfixRemovalStoreLikeCpp;
use crate::wdc4::Wdc4Reader;

/// C++ `MAX_UNIT_CONDITION_VALUES` (`DB2Structure.h:4343`).
pub const MAX_UNIT_CONDITION_VALUES_LIKE_CPP: usize = 8;

/// C++ `UnitConditionFlags::LogicOr` (`DBCEnums.h:2261`).
pub const UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP: u8 = 0x1;

/// C++ `UnitConditionMeta::Instance.TableHash` (`DB2Metadata.h:11396`).
pub const UNIT_CONDITION_TABLE_HASH_LIKE_CPP: u32 = 0x383D_75FD;

/// C++ `UnitConditionOp` (`DBCEnums.h:2266-2274`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum UnitConditionOpLikeCpp {
    EqualTo = 1,
    NotEqualTo = 2,
    LessThan = 3,
    LessThanOrEqualTo = 4,
    GreaterThan = 5,
    GreaterThanOrEqualTo = 6,
}

impl UnitConditionOpLikeCpp {
    #[must_use]
    pub const fn from_raw(raw: i8) -> Option<Self> {
        match raw {
            1 => Some(Self::EqualTo),
            2 => Some(Self::NotEqualTo),
            3 => Some(Self::LessThan),
            4 => Some(Self::LessThanOrEqualTo),
            5 => Some(Self::GreaterThan),
            6 => Some(Self::GreaterThanOrEqualTo),
            _ => None,
        }
    }
}

/// C++ `UnitConditionEntry` (`DB2Structure.h:4345-4354`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UnitConditionEntryLikeCpp {
    pub id: u32,
    pub flags: u8,
    pub variable: [u8; MAX_UNIT_CONDITION_VALUES_LIKE_CPP],
    pub op: [i8; MAX_UNIT_CONDITION_VALUES_LIKE_CPP],
    pub value: [i32; MAX_UNIT_CONDITION_VALUES_LIKE_CPP],
}

impl UnitConditionEntryLikeCpp {
    #[must_use]
    pub const fn is_logic_or(&self) -> bool {
        (self.flags & UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP) != 0
    }
}

/// Immutable `UnitCondition.db2` + `hotfixes.unit_condition` catalog (`sUnitConditionStore`).
#[derive(Debug, Clone, Default)]
pub struct UnitConditionStoreLikeCpp {
    table_hash: Option<u32>,
    by_id: HashMap<u32, UnitConditionEntryLikeCpp>,
}

static GLOBAL_UNIT_CONDITION_STORE_LIKE_CPP: OnceLock<
    RwLock<Option<Arc<UnitConditionStoreLikeCpp>>>,
> = OnceLock::new();

fn global_slot() -> &'static RwLock<Option<Arc<UnitConditionStoreLikeCpp>>> {
    GLOBAL_UNIT_CONDITION_STORE_LIKE_CPP.get_or_init(|| RwLock::new(None))
}

impl UnitConditionStoreLikeCpp {
    /// Construct a store directly from entries (primarily for tests).
    #[must_use]
    pub fn from_entries(entries: impl IntoIterator<Item = UnitConditionEntryLikeCpp>) -> Self {
        let mut by_id = HashMap::new();
        for entry in entries {
            by_id.insert(entry.id, entry);
        }
        Self {
            table_hash: Some(UNIT_CONDITION_TABLE_HASH_LIKE_CPP),
            by_id,
        }
    }

    /// Load `UnitCondition.db2` from `data_dir/dbc/<locale>/UnitCondition.db2`.
    ///
    /// Handles 0-field ID-only test fixtures cleanly by returning an empty payload map
    /// while preserving `table_hash`.
    pub fn load_from_wdc4(data_dir: &str, locale: &str) -> Result<Self> {
        let path = Path::new(data_dir)
            .join("dbc")
            .join(locale)
            .join("UnitCondition.db2");
        let reader = Wdc4Reader::open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let table_hash = Some(reader.table_hash());
        if reader.total_count() == 0 || reader.field_count() < 4 {
            return Ok(Self {
                table_hash,
                by_id: HashMap::new(),
            });
        }

        let mut by_id = HashMap::with_capacity(reader.total_count());
        for (id, idx) in reader.iter_records() {
            let flags = reader.get_field_u8(idx, 0);
            let mut variable = [0u8; MAX_UNIT_CONDITION_VALUES_LIKE_CPP];
            let mut op = [0i8; MAX_UNIT_CONDITION_VALUES_LIKE_CPP];
            let mut value = [0i32; MAX_UNIT_CONDITION_VALUES_LIKE_CPP];
            for i in 0..MAX_UNIT_CONDITION_VALUES_LIKE_CPP {
                variable[i] = reader.get_array_element(idx, 1, i, 8) as u8;
                op[i] = reader.get_array_i8(idx, 2, i);
                value[i] = reader.get_array_i32(idx, 3, i);
            }
            by_id.insert(
                id,
                UnitConditionEntryLikeCpp {
                    id,
                    flags,
                    variable,
                    op,
                    value,
                },
            );
        }
        Ok(Self { table_hash, by_id })
    }

    /// Apply SQL `hotfixes.unit_condition` rows (official then custom) and final hotfix removals.
    pub fn apply_hotfix_rows_and_removals(
        &mut self,
        rows: impl IntoIterator<Item = UnitConditionEntryLikeCpp>,
        removals: &Db2HotfixRemovalStoreLikeCpp,
    ) {
        for row in rows {
            self.by_id.insert(row.id, row);
        }
        let table_hash = self
            .table_hash
            .unwrap_or(UNIT_CONDITION_TABLE_HASH_LIKE_CPP);
        self.by_id.retain(|&id, _| {
            i32::try_from(id)
                .map(|record_id| !removals.contains_like_cpp(table_hash, record_id))
                .unwrap_or(true)
        });
    }

    #[must_use]
    pub fn get(&self, id: u32) -> Option<&UnitConditionEntryLikeCpp> {
        self.by_id.get(&id)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Install the process-wide `sUnitConditionStore`.
    pub fn install_global_live_store_like_cpp(store: Arc<Self>) {
        if let Ok(mut guard) = global_slot().write() {
            *guard = Some(store);
        }
    }

    /// Read the active process-wide `sUnitConditionStore`, if loaded.
    #[must_use]
    pub fn global_live_store_like_cpp() -> Option<Arc<Self>> {
        global_slot().read().ok()?.as_ref().cloned()
    }

    /// Clear the process-wide store (used by tests).
    pub fn clear_global_live_store_like_cpp() {
        if let Ok(mut guard) = global_slot().write() {
            *guard = None;
        }
    }
}
