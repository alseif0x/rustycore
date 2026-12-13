//! Trait tree DB2 readers.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use tracing::info;

use crate::skill_talent::SkillLineXTraitTreeStore;
use crate::wdc4::Wdc4Reader;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitCondEntry {
    pub id: u32,
    pub cond_type: i32,
    pub trait_tree_id: u32,
    pub granted_ranks: i32,
    pub quest_id: i32,
    pub achievement_id: i32,
    pub spec_set_id: i32,
    pub trait_node_group_id: i32,
    pub trait_node_id: i32,
    pub trait_currency_id: i32,
    pub spent_amount_required: i32,
    pub flags: i32,
    pub required_level: i32,
    pub free_shared_string_id: i32,
    pub spend_more_shared_string_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitCostEntry {
    pub id: u32,
    pub internal_name: String,
    pub amount: i32,
    pub trait_currency_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitCurrencyEntry {
    pub id: u32,
    pub currency_type: i32,
    pub currency_types_id: i32,
    pub flags: i32,
    pub icon: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitCurrencySourceEntry {
    pub id: u32,
    pub requirement: String,
    pub trait_currency_id: u32,
    pub amount: i32,
    pub quest_id: i32,
    pub achievement_id: i32,
    pub player_level: i32,
    pub trait_node_entry_id: i32,
    pub order_index: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitDefinitionEntry {
    pub id: u32,
    pub override_name: String,
    pub override_subtext: String,
    pub override_description: String,
    pub spell_id: i32,
    pub override_icon: i32,
    pub overrides_spell_id: i32,
    pub visible_spell_id: i32,
}

/// C++ `DBCEnums.h:2200` `TraitPointsOperationType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum TraitPointsOperationTypeLikeCpp {
    None = -1,
    Set = 0,
    Multiply = 1,
}

impl TraitPointsOperationTypeLikeCpp {
    #[must_use]
    pub const fn from_raw_like_cpp(raw: i32) -> Self {
        match raw {
            0 => Self::Set,
            1 => Self::Multiply,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitDefinitionEffectPointsEntry {
    pub id: u32,
    pub trait_definition_id: u32,
    pub effect_index: i32,
    pub operation_type: i32,
    pub curve_id: i32,
}

impl TraitDefinitionEffectPointsEntry {
    #[must_use]
    pub const fn operation_type_like_cpp(&self) -> TraitPointsOperationTypeLikeCpp {
        TraitPointsOperationTypeLikeCpp::from_raw_like_cpp(self.operation_type)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitEdgeEntry {
    pub id: u32,
    pub visual_style: i32,
    pub left_trait_node_id: u32,
    pub right_trait_node_id: i32,
    pub edge_type: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeEntry {
    pub id: u32,
    pub trait_tree_id: u32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub node_type: u8,
    pub flags: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeEntryEntry {
    pub id: u32,
    pub trait_definition_id: i32,
    pub max_ranks: i32,
    pub node_entry_type: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeEntryXTraitCondEntry {
    pub id: u32,
    pub trait_cond_id: i32,
    pub trait_node_entry_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeEntryXTraitCostEntry {
    pub id: u32,
    pub trait_node_entry_id: u32,
    pub trait_cost_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeGroupEntry {
    pub id: u32,
    pub trait_tree_id: u32,
    pub flags: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeGroupXTraitCondEntry {
    pub id: u32,
    pub trait_cond_id: i32,
    pub trait_node_group_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeGroupXTraitCostEntry {
    pub id: u32,
    pub trait_node_group_id: u32,
    pub trait_cost_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeGroupXTraitNodeEntry {
    pub id: u32,
    pub trait_node_group_id: u32,
    pub trait_node_id: i32,
    pub index: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeXTraitCondEntry {
    pub id: u32,
    pub trait_cond_id: i32,
    pub trait_node_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeXTraitCostEntry {
    pub id: u32,
    pub trait_node_id: u32,
    pub trait_cost_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitNodeXTraitNodeEntryEntry {
    pub id: u32,
    pub trait_node_id: u32,
    pub trait_node_entry_id: i32,
    pub index: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraitTreeEntry {
    pub id: u32,
    pub trait_system_id: u32,
    pub unused1000_1: i32,
    pub first_trait_node_id: i32,
    pub player_condition_id: i32,
    pub flags: i32,
    pub unused1000_2: f32,
    pub unused1000_3: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitTreeLoadoutEntry {
    pub id: u32,
    pub trait_tree_id: u32,
    pub chr_specialization_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitTreeLoadoutEntryEntry {
    pub id: u32,
    pub trait_tree_loadout_id: u32,
    pub selected_trait_node_id: i32,
    pub selected_trait_node_entry_id: i32,
    pub num_points: i32,
    pub order_index: i32,
}

/// Immutable selection from `TraitTreeLoadoutEntry.db2`, retained in the process-owned
/// TraitMgr projection. The runtime does not expose DB2 rows directly to Player state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraitTreeLoadoutSelectionLikeCpp {
    pub trait_tree_id: u32,
    pub selected_trait_node_id: i32,
    pub selected_trait_node_entry_id: i32,
    pub num_points: i32,
    pub order_index: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitTreeXTraitCostEntry {
    pub id: u32,
    pub trait_tree_id: u32,
    pub trait_cost_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitTreeXTraitCurrencyEntry {
    pub id: u32,
    pub index: i32,
    pub trait_tree_id: u32,
    pub trait_currency_id: i32,
}

macro_rules! db2_store {
    ($store:ident, $entry:ty) => {
        pub struct $store {
            entries: HashMap<u32, $entry>,
            table_hash_like_cpp: Option<u32>,
        }

        impl $store {
            pub fn from_entries(entries: impl IntoIterator<Item = $entry>) -> Self {
                Self {
                    entries: entries.into_iter().map(|entry| (entry.id, entry)).collect(),
                    table_hash_like_cpp: None,
                }
            }

            fn from_entries_with_table_hash_like_cpp(
                entries: impl IntoIterator<Item = $entry>,
                table_hash: u32,
            ) -> Self {
                Self {
                    entries: entries.into_iter().map(|entry| (entry.id, entry)).collect(),
                    table_hash_like_cpp: Some(table_hash),
                }
            }

            pub fn table_hash_like_cpp(&self) -> Option<u32> {
                self.table_hash_like_cpp
            }

            pub fn get(&self, id: u32) -> Option<&$entry> {
                self.entries.get(&id)
            }

            pub fn len(&self) -> usize {
                self.entries.len()
            }

            pub fn is_empty(&self) -> bool {
                self.entries.is_empty()
            }

            pub fn iter(&self) -> impl Iterator<Item = &$entry> {
                self.entries.values()
            }
        }
    };
}

db2_store!(TraitCondStore, TraitCondEntry);
db2_store!(TraitCostStore, TraitCostEntry);
db2_store!(TraitCurrencyStore, TraitCurrencyEntry);
db2_store!(TraitCurrencySourceStore, TraitCurrencySourceEntry);
db2_store!(TraitDefinitionStore, TraitDefinitionEntry);
db2_store!(
    TraitDefinitionEffectPointsStore,
    TraitDefinitionEffectPointsEntry
);
db2_store!(TraitEdgeStore, TraitEdgeEntry);
db2_store!(TraitNodeStore, TraitNodeEntry);
db2_store!(TraitNodeEntryStore, TraitNodeEntryEntry);
db2_store!(TraitNodeEntryXTraitCondStore, TraitNodeEntryXTraitCondEntry);
db2_store!(TraitNodeEntryXTraitCostStore, TraitNodeEntryXTraitCostEntry);
db2_store!(TraitNodeGroupStore, TraitNodeGroupEntry);
db2_store!(TraitNodeGroupXTraitCondStore, TraitNodeGroupXTraitCondEntry);
db2_store!(TraitNodeGroupXTraitCostStore, TraitNodeGroupXTraitCostEntry);
db2_store!(TraitNodeGroupXTraitNodeStore, TraitNodeGroupXTraitNodeEntry);
db2_store!(TraitNodeXTraitCondStore, TraitNodeXTraitCondEntry);
db2_store!(TraitNodeXTraitCostStore, TraitNodeXTraitCostEntry);
db2_store!(TraitNodeXTraitNodeEntryStore, TraitNodeXTraitNodeEntryEntry);
db2_store!(TraitTreeStore, TraitTreeEntry);
db2_store!(TraitTreeLoadoutStore, TraitTreeLoadoutEntry);
db2_store!(TraitTreeLoadoutEntryStore, TraitTreeLoadoutEntryEntry);
db2_store!(TraitTreeXTraitCostStore, TraitTreeXTraitCostEntry);
db2_store!(TraitTreeXTraitCurrencyStore, TraitTreeXTraitCurrencyEntry);

#[path = "trait_tree_hotfix.rs"]
mod trait_tree_hotfix;
#[path = "trait_tree_locale.rs"]
mod trait_tree_locale;
#[path = "trait_tree_semantics.rs"]
mod trait_tree_semantics;
pub use trait_tree_hotfix::{
    TraitCatalogLocaleOverlayRowLikeCpp, TraitCatalogOverlayRowLikeCpp,
    TraitCatalogOverlayTableLikeCpp, TraitCatalogOverlayValueLikeCpp,
    compose_trait_currency_source_locale_like_cpp, compose_trait_definition_locale_like_cpp,
};
pub use trait_tree_locale::{
    TraitCurrencySourceLocaleEntry, TraitCurrencySourceLocaleStore, TraitDefinitionLocaleEntry,
    TraitDefinitionLocaleStore,
};
pub use trait_tree_semantics::{
    TraitConfigEntryLikeCpp, TraitConfigValidationResultLikeCpp, TraitPlayerFactsLikeCpp,
};

#[path = "trait_tree_skill_line_index.rs"]
mod trait_tree_skill_line_index;

/// The startup projection built by C++ `TraitMgr::Load` from `SkillLineXTraitTree`.
/// It deliberately stores only validated immutable IDs; trait rules, costs and conditions remain owned by their respective stores.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TraitTreeSkillLineIndexLikeCpp {
    trees_by_skill_line: BTreeMap<u32, Vec<u32>>,
    trees_by_trait_system: BTreeMap<u32, Vec<u32>>,
    skill_line_by_class: BTreeMap<u8, u32>,
    nodes_by_tree: BTreeMap<u32, Vec<u32>>,
    entries_by_node: BTreeMap<u32, Vec<u32>>,
    groups_by_node: BTreeMap<u32, Vec<u32>>,
    parents_by_node: BTreeMap<u32, Vec<(u32, i32)>>,
    tree_costs: BTreeMap<u32, Vec<u32>>,
    node_costs: BTreeMap<u32, Vec<u32>>,
    group_costs: BTreeMap<u32, Vec<u32>>,
    entry_costs: BTreeMap<u32, Vec<u32>>,
    node_conditions: BTreeMap<u32, Vec<u32>>,
    group_conditions: BTreeMap<u32, Vec<u32>>,
    entry_conditions: BTreeMap<u32, Vec<u32>>,
    loadouts_by_specialization: BTreeMap<i32, Vec<TraitTreeLoadoutSelectionLikeCpp>>,
    trees: BTreeMap<u32, TraitTreeEntry>,
    nodes: BTreeMap<u32, TraitNodeEntry>,
    node_entries: BTreeMap<u32, TraitNodeEntryEntry>,
    groups: BTreeMap<u32, TraitNodeGroupEntry>,
    costs: BTreeMap<u32, TraitCostEntry>,
    conditions: BTreeMap<u32, TraitCondEntry>,
    currencies_by_tree: BTreeMap<u32, Vec<TraitCurrencyEntry>>,
    currency_sources_by_currency: BTreeMap<u32, Vec<TraitCurrencySourceEntry>>,
    spec_set_members: BTreeSet<(i32, i32)>,
    effect_points_by_definition: BTreeMap<u32, Vec<TraitDefinitionEffectPointsEntry>>,
    definition_locales: TraitDefinitionLocaleStore,
    currency_source_locales: TraitCurrencySourceLocaleStore,
    graph_loaded: bool,
}

impl TraitCondStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitCond.db2", |id, idx, r| {
            TraitCondEntry {
                id,
                cond_type: r.get_field_i32(idx, 1),
                trait_tree_id: r.get_field_u32(idx, 2),
                granted_ranks: r.get_field_i32(idx, 3),
                quest_id: r.get_field_i32(idx, 4),
                achievement_id: r.get_field_i32(idx, 5),
                spec_set_id: r.get_field_i32(idx, 6),
                trait_node_group_id: r.get_field_i32(idx, 7),
                trait_node_id: r.get_field_i32(idx, 8),
                trait_currency_id: r.get_field_i32(idx, 9),
                spent_amount_required: r.get_field_i32(idx, 10),
                flags: r.get_field_i32(idx, 11),
                required_level: r.get_field_i32(idx, 12),
                free_shared_string_id: r.get_field_i32(idx, 13),
                spend_more_shared_string_id: r.get_field_i32(idx, 14),
            }
        })
    }
}

impl TraitCostStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitCost.db2", |id, idx, r| {
            TraitCostEntry {
                id,
                internal_name: r.get_field_string(idx, 0),
                amount: r.get_field_i32(idx, 2),
                trait_currency_id: r.get_field_i32(idx, 3),
            }
        })
    }
}

impl TraitCurrencyStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitCurrency.db2", |id, idx, r| {
            TraitCurrencyEntry {
                id,
                currency_type: r.get_field_i32(idx, 1),
                currency_types_id: r.get_field_i32(idx, 2),
                flags: r.get_field_i32(idx, 3),
                icon: r.get_field_i32(idx, 4),
            }
        })
    }
}

impl TraitCurrencySourceStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitCurrencySource.db2", |id, idx, r| {
            TraitCurrencySourceEntry {
                id,
                requirement: r.get_field_string(idx, 0),
                trait_currency_id: r.get_field_u32(idx, 2),
                amount: r.get_field_i32(idx, 3),
                quest_id: r.get_field_i32(idx, 4),
                achievement_id: r.get_field_i32(idx, 5),
                player_level: r.get_field_i32(idx, 6),
                trait_node_entry_id: r.get_field_i32(idx, 7),
                order_index: r.get_field_i32(idx, 8),
            }
        })
    }
}

impl TraitDefinitionStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitDefinition.db2", |id, idx, r| {
            TraitDefinitionEntry {
                id,
                override_name: r.get_field_string(idx, 0),
                override_subtext: r.get_field_string(idx, 1),
                override_description: r.get_field_string(idx, 2),
                spell_id: r.get_field_i32(idx, 4),
                override_icon: r.get_field_i32(idx, 5),
                overrides_spell_id: r.get_field_i32(idx, 6),
                visible_spell_id: r.get_field_i32(idx, 7),
            }
        })
    }
}

impl TraitDefinitionEffectPointsStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitDefinitionEffectPoints.db2",
            |id, idx, r| TraitDefinitionEffectPointsEntry {
                id,
                trait_definition_id: r.get_relationship_id(idx).unwrap_or(0),
                effect_index: r.get_field_i32(idx, 2),
                operation_type: r.get_field_i32(idx, 3),
                curve_id: r.get_field_i32(idx, 4),
            },
        )
    }
}

impl TraitEdgeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitEdge.db2", |id, idx, r| {
            TraitEdgeEntry {
                id,
                visual_style: r.get_field_i32(idx, 1),
                left_trait_node_id: r.get_relationship_id(idx).unwrap_or(0),
                right_trait_node_id: r.get_field_i32(idx, 3),
                edge_type: r.get_field_i32(idx, 4),
            }
        })
    }
}

impl TraitNodeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitNode.db2", |id, idx, r| {
            TraitNodeEntry {
                id,
                trait_tree_id: r.get_relationship_id(idx).unwrap_or(0),
                pos_x: r.get_field_i32(idx, 2),
                pos_y: r.get_field_i32(idx, 3),
                node_type: r.get_field_u8(idx, 4),
                flags: r.get_field_i32(idx, 5),
            }
        })
    }
}

impl TraitNodeEntryStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitNodeEntry.db2", |id, idx, r| {
            TraitNodeEntryEntry {
                id,
                trait_definition_id: r.get_field_i32(idx, 1),
                max_ranks: r.get_field_i32(idx, 2),
                node_entry_type: r.get_field_u8(idx, 3),
            }
        })
    }
}

impl TraitNodeEntryXTraitCondStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitNodeEntryXTraitCond.db2",
            |id, idx, r| TraitNodeEntryXTraitCondEntry {
                id,
                trait_cond_id: r.get_field_i32(idx, 1),
                trait_node_entry_id: r.get_relationship_id(idx).unwrap_or(0),
            },
        )
    }
}

impl TraitNodeEntryXTraitCostStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitNodeEntryXTraitCost.db2",
            |id, idx, r| TraitNodeEntryXTraitCostEntry {
                id,
                trait_node_entry_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_cost_id: r.get_field_i32(idx, 2),
            },
        )
    }
}

impl TraitNodeGroupStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitNodeGroup.db2", |id, idx, r| {
            TraitNodeGroupEntry {
                id,
                trait_tree_id: r.get_relationship_id(idx).unwrap_or(0),
                flags: r.get_field_i32(idx, 2),
            }
        })
    }
}

impl TraitNodeGroupXTraitCondStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitNodeGroupXTraitCond.db2",
            |id, idx, r| TraitNodeGroupXTraitCondEntry {
                id,
                trait_cond_id: r.get_field_i32(idx, 1),
                trait_node_group_id: r.get_relationship_id(idx).unwrap_or(0),
            },
        )
    }
}

impl TraitNodeGroupXTraitCostStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitNodeGroupXTraitCost.db2",
            |id, idx, r| TraitNodeGroupXTraitCostEntry {
                id,
                trait_node_group_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_cost_id: r.get_field_i32(idx, 2),
            },
        )
    }
}

impl TraitNodeGroupXTraitNodeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitNodeGroupXTraitNode.db2",
            |id, idx, r| TraitNodeGroupXTraitNodeEntry {
                id,
                trait_node_group_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_node_id: r.get_field_i32(idx, 2),
                index: r.get_field_i32(idx, 3),
            },
        )
    }
}

impl TraitNodeXTraitCondStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitNodeXTraitCond.db2", |id, idx, r| {
            TraitNodeXTraitCondEntry {
                id,
                trait_cond_id: r.get_field_i32(idx, 1),
                trait_node_id: r.get_relationship_id(idx).unwrap_or(0),
            }
        })
    }
}

impl TraitNodeXTraitCostStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitNodeXTraitCost.db2", |id, idx, r| {
            TraitNodeXTraitCostEntry {
                id,
                trait_node_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_cost_id: r.get_field_i32(idx, 2),
            }
        })
    }
}

impl TraitNodeXTraitNodeEntryStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitNodeXTraitNodeEntry.db2",
            |id, idx, r| TraitNodeXTraitNodeEntryEntry {
                id,
                trait_node_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_node_entry_id: r.get_field_i32(idx, 2),
                index: r.get_field_i32(idx, 3),
            },
        )
    }
}

impl TraitTreeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitTree.db2", |id, idx, r| {
            TraitTreeEntry {
                id,
                trait_system_id: r.get_field_u32(idx, 1),
                unused1000_1: r.get_field_i32(idx, 2),
                first_trait_node_id: r.get_field_i32(idx, 3),
                player_condition_id: r.get_field_i32(idx, 4),
                flags: r.get_field_i32(idx, 5),
                unused1000_2: f32_field(r, idx, 6),
                unused1000_3: f32_field(r, idx, 7),
            }
        })
    }
}

impl TraitTreeLoadoutStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitTreeLoadout.db2", |id, idx, r| {
            TraitTreeLoadoutEntry {
                id,
                trait_tree_id: r.get_relationship_id(idx).unwrap_or(0),
                chr_specialization_id: r.get_field_i32(idx, 2),
            }
        })
    }
}

impl TraitTreeLoadoutEntryStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitTreeLoadoutEntry.db2",
            |id, idx, r| TraitTreeLoadoutEntryEntry {
                id,
                trait_tree_loadout_id: r.get_relationship_id(idx).unwrap_or(0),
                selected_trait_node_id: r.get_field_i32(idx, 2),
                selected_trait_node_entry_id: r.get_field_i32(idx, 3),
                num_points: r.get_field_i32(idx, 4),
                order_index: r.get_field_i32(idx, 5),
            },
        )
    }
}

impl TraitTreeXTraitCostStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TraitTreeXTraitCost.db2", |id, idx, r| {
            TraitTreeXTraitCostEntry {
                id,
                trait_tree_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_cost_id: r.get_field_i32(idx, 2),
            }
        })
    }
}

impl TraitTreeXTraitCurrencyStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "TraitTreeXTraitCurrency.db2",
            |id, idx, r| TraitTreeXTraitCurrencyEntry {
                id,
                index: r.get_field_i32(idx, 1),
                trait_tree_id: r.get_relationship_id(idx).unwrap_or(0),
                trait_currency_id: r.get_field_i32(idx, 3),
            },
        )
    }
}

fn load_store<T, S>(
    data_dir: &str,
    locale: &str,
    file_name: &str,
    mut read: impl FnMut(u32, usize, &Wdc4Reader) -> T,
) -> Result<S>
where
    S: FromEntries<T>,
{
    let path = Path::new(data_dir).join("dbc").join(locale).join(file_name);
    let reader =
        Wdc4Reader::open(&path).with_context(|| format!("failed to open {}", path.display()))?;

    let mut entries = Vec::with_capacity(reader.total_count());
    for (id, idx) in reader.iter_records() {
        entries.push(read(id, idx, &reader));
    }

    let store = S::from_entries_with_table_hash_like_cpp(entries, reader.table_hash());
    info!("Loaded {} rows from {}", store.len(), path.display());
    Ok(store)
}

fn f32_field(reader: &Wdc4Reader, record_idx: usize, field: usize) -> f32 {
    f32::from_bits(reader.get_field_u32(record_idx, field))
}

trait FromEntries<T> {
    fn from_entries_with_table_hash_like_cpp(
        entries: impl IntoIterator<Item = T>,
        table_hash: u32,
    ) -> Self;
    fn len(&self) -> usize;
}

macro_rules! impl_from_entries {
    ($store:ident, $entry:ty) => {
        impl FromEntries<$entry> for $store {
            fn from_entries_with_table_hash_like_cpp(
                entries: impl IntoIterator<Item = $entry>,
                table_hash: u32,
            ) -> Self {
                Self::from_entries_with_table_hash_like_cpp(entries, table_hash)
            }

            fn len(&self) -> usize {
                self.len()
            }
        }
    };
}

impl_from_entries!(TraitCondStore, TraitCondEntry);
impl_from_entries!(TraitCostStore, TraitCostEntry);
impl_from_entries!(TraitCurrencyStore, TraitCurrencyEntry);
impl_from_entries!(TraitCurrencySourceStore, TraitCurrencySourceEntry);
impl_from_entries!(TraitDefinitionStore, TraitDefinitionEntry);
impl_from_entries!(
    TraitDefinitionEffectPointsStore,
    TraitDefinitionEffectPointsEntry
);
impl_from_entries!(TraitEdgeStore, TraitEdgeEntry);
impl_from_entries!(TraitNodeStore, TraitNodeEntry);
impl_from_entries!(TraitNodeEntryStore, TraitNodeEntryEntry);
impl_from_entries!(TraitNodeEntryXTraitCondStore, TraitNodeEntryXTraitCondEntry);
impl_from_entries!(TraitNodeEntryXTraitCostStore, TraitNodeEntryXTraitCostEntry);
impl_from_entries!(TraitNodeGroupStore, TraitNodeGroupEntry);
impl_from_entries!(TraitNodeGroupXTraitCondStore, TraitNodeGroupXTraitCondEntry);
impl_from_entries!(TraitNodeGroupXTraitCostStore, TraitNodeGroupXTraitCostEntry);
impl_from_entries!(TraitNodeGroupXTraitNodeStore, TraitNodeGroupXTraitNodeEntry);
impl_from_entries!(TraitNodeXTraitCondStore, TraitNodeXTraitCondEntry);
impl_from_entries!(TraitNodeXTraitCostStore, TraitNodeXTraitCostEntry);
impl_from_entries!(TraitNodeXTraitNodeEntryStore, TraitNodeXTraitNodeEntryEntry);
impl_from_entries!(TraitTreeStore, TraitTreeEntry);
impl_from_entries!(TraitTreeLoadoutStore, TraitTreeLoadoutEntry);
impl_from_entries!(TraitTreeLoadoutEntryStore, TraitTreeLoadoutEntryEntry);
impl_from_entries!(TraitTreeXTraitCostStore, TraitTreeXTraitCostEntry);
impl_from_entries!(TraitTreeXTraitCurrencyStore, TraitTreeXTraitCurrencyEntry);

#[cfg(test)]
#[path = "trait_tree_tests.rs"]
mod tests;
