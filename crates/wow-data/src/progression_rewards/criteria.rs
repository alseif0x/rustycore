//! Criteria packets.
//!
//! Separated from progression_rewards.rs under #691.

use super::*;

/// Canonical 3.4.3 `Achievement.db2` row (`AchievementMeta`, 15 fields, `IndexField = 3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementEntry {
    pub id: u32,
    pub description: String,
    pub title: String,
    pub reward: String,
    pub instance_id: i16,
    pub faction: i8,
    pub supercedes: i16,
    pub category: i16,
    pub minimum_criteria: i8,
    pub points: i8,
    pub flags: i32,
    pub ui_order: i16,
    pub icon_file_id: i32,
    pub criteria_tree: u32,
    pub shares_criteria: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementCategoryEntry {
    pub id: u32,
    pub name: String,
    pub parent: i16,
    pub ui_order: i8,
}

/// Canonical 3.4.3 `Criteria.db2` row (`CriteriaMeta`, 11 fields, `IndexField = -1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriteriaEntry {
    pub id: u32,
    pub criteria_type: i16,
    pub asset: i32,
    pub modifier_tree_id: u32,
    pub start_event: i32,
    pub start_asset: i32,
    pub start_timer: u16,
    pub fail_event: i32,
    pub fail_asset: i32,
    pub flags: i32,
    pub eligibility_world_state_id: i16,
    pub eligibility_world_state_value: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriteriaTreeEntry {
    pub id: u32,
    pub description: String,
    pub parent: u32,
    pub amount: u32,
    pub operator: i32,
    pub criteria_id: u32,
    pub order_index: i32,
    pub flags: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifierTreeEntry {
    pub id: u32,
    pub parent: u32,
    pub operator: i8,
    pub amount: i8,
    pub modifier_type: i32,
    pub asset: i32,
    pub secondary_asset: i32,
    pub tertiary_asset: i8,
}

impl AchievementStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "Achievement.db2", |id, idx, r| {
            AchievementEntry {
                id,
                description: r.get_field_string(idx, 0),
                title: r.get_field_string(idx, 1),
                reward: r.get_field_string(idx, 2),
                instance_id: r.get_field_i16(idx, 4),
                faction: r.get_field_i8(idx, 5),
                supercedes: r.get_field_i16(idx, 6),
                category: r.get_field_i16(idx, 7),
                minimum_criteria: r.get_field_i8(idx, 8),
                points: r.get_field_i8(idx, 9),
                flags: r.get_field_i32(idx, 10),
                ui_order: r.get_field_i16(idx, 11),
                icon_file_id: r.get_field_i32(idx, 12),
                criteria_tree: r.get_field_u32(idx, 13),
                shares_criteria: r.get_field_i16(idx, 14),
            }
        })
    }
}

impl AchievementCategoryStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "Achievement_Category.db2",
            |id, idx, r| AchievementCategoryEntry {
                id,
                name: r.get_field_string(idx, 0),
                parent: r.get_field_i16(idx, 2),
                ui_order: r.get_field_i8(idx, 3),
            },
        )
    }
}

impl CriteriaStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "Criteria.db2", |id, idx, r| {
            CriteriaEntry {
                id,
                criteria_type: r.get_field_i16(idx, 0),
                asset: r.get_field_i32(idx, 1),
                modifier_tree_id: r.get_field_u32(idx, 2),
                start_event: r.get_field_i32(idx, 3),
                start_asset: r.get_field_i32(idx, 4),
                start_timer: r.get_field_u16(idx, 5),
                fail_event: r.get_field_i32(idx, 6),
                fail_asset: r.get_field_i32(idx, 7),
                flags: r.get_field_i32(idx, 8),
                eligibility_world_state_id: r.get_field_i16(idx, 9),
                eligibility_world_state_value: r.get_field_i8(idx, 10),
            }
        })
    }
}

impl CriteriaTreeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "CriteriaTree.db2", |id, idx, r| {
            CriteriaTreeEntry {
                id,
                description: r.get_field_string(idx, 0),
                parent: r.get_field_u32(idx, 1),
                amount: r.get_field_u32(idx, 2),
                operator: r.get_field_i32(idx, 3),
                criteria_id: r.get_field_u32(idx, 4),
                order_index: r.get_field_i32(idx, 5),
                flags: r.get_field_i32(idx, 6),
            }
        })
    }
}

impl ModifierTreeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ModifierTree.db2", |id, idx, r| {
            ModifierTreeEntry {
                id,
                parent: r.get_field_u32(idx, 0),
                operator: r.get_field_i8(idx, 1),
                amount: r.get_field_i8(idx, 2),
                modifier_type: r.get_field_i32(idx, 3),
                asset: r.get_field_i32(idx, 4),
                secondary_asset: r.get_field_i32(idx, 5),
                tertiary_asset: r.get_field_i8(idx, 6),
            }
        })
    }
}
