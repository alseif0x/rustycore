//! Skill, talent, PvP, glyph and journal DB2 readers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use tracing::{info, warn};

use crate::Db2HotfixRemovalStoreLikeCpp;
use crate::wdc4::Wdc4Reader;

mod loaders;
use self::loaders::FromEntries;
#[cfg(test)]
use self::loaders::{
    compose_effective_skill_line_acquisition_fields_like_cpp,
    compose_effective_skill_line_acquisition_payloads_like_cpp,
    compose_effective_skill_line_ids_like_cpp,
};

#[cfg(test)]
#[path = "skill_talent/tests/mod.rs"]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphBindableSpellEntry {
    pub id: u32,
    pub spell_id: i32,
    pub glyph_properties_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphPropertiesEntry {
    pub id: u32,
    pub spell_id: u32,
    pub glyph_type: u8,
    pub glyph_exclusive_category_id: u8,
    pub spell_icon_file_data_id: i32,
    pub glyph_slot_flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphRequiredSpecEntry {
    pub id: u32,
    pub chr_specialization_id: u16,
    pub glyph_properties_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphSlotEntry {
    pub id: u32,
    pub tooltip: i32,
    pub slot_type: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JournalEncounterEntry {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub map: [f32; 2],
    pub journal_instance_id: u16,
    pub order_index: u32,
    pub first_section_id: u16,
    pub ui_map_id: u16,
    pub map_display_condition_id: u32,
    pub flags: i32,
    pub difficulty_mask: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEncounterSectionEntry {
    pub id: u32,
    pub title: String,
    pub body_text: String,
    pub journal_encounter_id: u16,
    pub order_index: u8,
    pub parent_section_id: u16,
    pub first_child_section_id: u16,
    pub next_sibling_section_id: u16,
    pub section_type: u8,
    pub icon_creature_display_info_id: u32,
    pub ui_model_scene_id: i32,
    pub spell_id: i32,
    pub icon_file_data_id: i32,
    pub flags: i32,
    pub icon_flags: i32,
    pub difficulty_mask: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalInstanceEntry {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub map_id: u16,
    pub background_file_data_id: i32,
    pub button_file_data_id: i32,
    pub button_small_file_data_id: i32,
    pub lore_file_data_id: i32,
    pub flags: i32,
    pub area_id: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalTierEntry {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvpSeasonEntry {
    pub id: u32,
    pub milestone_season: i32,
    pub alliance_achievement_id: i32,
    pub horde_achievement_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvpTalentEntry {
    pub id: u32,
    pub description: String,
    pub spec_id: u32,
    pub spell_id: i32,
    pub overrides_spell_id: i32,
    pub flags: i32,
    pub action_bar_spell_id: i32,
    pub pvp_talent_category_id: i32,
    pub level_required: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvpTalentCategoryEntry {
    pub id: u32,
    pub talent_slot_mask: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvpTalentSlotUnlockEntry {
    pub id: u32,
    pub slot: i8,
    pub level_required: i32,
    pub death_knight_level_required: i32,
    pub demon_hunter_level_required: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvpTierEntry {
    pub id: u32,
    pub name: String,
    pub min_rating: i16,
    pub max_rating: i16,
    pub prev_tier: i32,
    pub next_tier: i32,
    pub bracket_id: u8,
    pub rank: u8,
    pub rank_icon_file_data_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLineEntry {
    pub id: u32,
    pub display_name: String,
    pub alternate_verb: String,
    pub description: String,
    pub horde_display_name: String,
    pub override_source_info_display_name: String,
    pub category_id: i8,
    pub spell_icon_file_id: i32,
    pub can_link: i8,
    pub parent_skill_line_id: u32,
    pub parent_tier_index: i32,
    pub flags: u16,
    pub spell_book_spell_id: i32,
}

/// Acquisition-relevant C++ `SkillLineEntry` payload.
///
/// Keeping this projection separate from [`SkillLineEntry`] lets SQL-only
/// effective records participate in authorization without manufacturing
/// localized or otherwise unhydrated fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillLineAcquisitionFieldsLikeCpp {
    pub category_id: i8,
    pub parent_skill_line_id: u32,
    pub parent_tier_index: i32,
}

/// Raw Hotfix projection used to compose the effective SkillLine catalog.
/// Wide values let the data owner retain an invalid overlay identity while
/// classifying its acquisition payload as incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillLineHotfixOverlayLikeCpp {
    pub id: u32,
    pub category_id: i128,
    pub parent_skill_line_id: i128,
    pub parent_tier_index: i128,
}

/// Coverage of the acquisition payload for one `SkillLine` record ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillLineAcquisitionPayloadLikeCpp {
    /// The record is absent from the final effective C++ identity set.
    Absent,
    /// The identity is effective, but Rust has not hydrated every required field.
    Incomplete,
    /// Every field needed by profession classification and parent activation is available.
    Complete(SkillLineAcquisitionFieldsLikeCpp),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLineXTraitTreeEntry {
    pub id: u32,
    pub skill_line_id: u32,
    pub trait_tree_id: i32,
    pub order_index: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalentEntry {
    pub id: u32,
    pub description: String,
    pub tier_id: u8,
    pub flags: u8,
    pub column_index: u8,
    pub tab_id: u16,
    pub class_id: u8,
    pub spec_id: u16,
    pub spell_id: i32,
    pub overrides_spell_id: i32,
    pub required_spell_id: i32,
    pub category_mask: [i32; 2],
    pub spell_rank: [i32; 9],
    pub prereq_talent: [i32; 3],
    pub prereq_rank: [i32; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalentTabEntry {
    pub id: u32,
    pub name: String,
    pub background_file: String,
    pub order_index: i32,
    pub race_mask: i32,
    pub class_mask: i32,
    pub pet_talent_mask: i32,
    pub spell_icon_id: i32,
}

macro_rules! db2_store {
    ($store:ident, $entry:ty) => {
        pub struct $store {
            entries: HashMap<u32, $entry>,
        }

        impl $store {
            pub fn from_entries(entries: impl IntoIterator<Item = $entry>) -> Self {
                Self {
                    entries: entries.into_iter().map(|entry| (entry.id, entry)).collect(),
                }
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
        }
    };
}

db2_store!(GlyphBindableSpellStore, GlyphBindableSpellEntry);
db2_store!(GlyphPropertiesStore, GlyphPropertiesEntry);
db2_store!(GlyphRequiredSpecStore, GlyphRequiredSpecEntry);
db2_store!(GlyphSlotStore, GlyphSlotEntry);
db2_store!(JournalEncounterStore, JournalEncounterEntry);
db2_store!(JournalEncounterSectionStore, JournalEncounterSectionEntry);
db2_store!(JournalInstanceStore, JournalInstanceEntry);
db2_store!(JournalTierStore, JournalTierEntry);
db2_store!(PvpSeasonStore, PvpSeasonEntry);
db2_store!(PvpTalentStore, PvpTalentEntry);
db2_store!(PvpTalentCategoryStore, PvpTalentCategoryEntry);
db2_store!(PvpTalentSlotUnlockStore, PvpTalentSlotUnlockEntry);
db2_store!(PvpTierStore, PvpTierEntry);
db2_store!(TalentStore, TalentEntry);
db2_store!(TalentTabStore, TalentTabEntry);

/// Effective `SkillLineXTraitTree` records used by the represented `TraitMgr`
/// projection. The WDC4 table hash is retained so C++ `RecordRemoved`
/// tombstones cannot be applied to a different DB2 store accidentally.
pub struct SkillLineXTraitTreeStore {
    entries: HashMap<u32, SkillLineXTraitTreeEntry>,
    table_hash_like_cpp: Option<u32>,
}

impl SkillLineXTraitTreeStore {
    pub fn from_entries(entries: impl IntoIterator<Item = SkillLineXTraitTreeEntry>) -> Self {
        Self::from_entries_with_table_hash_like_cpp(entries, None)
    }

    fn from_entries_with_table_hash_like_cpp(
        entries: impl IntoIterator<Item = SkillLineXTraitTreeEntry>,
        table_hash: Option<u32>,
    ) -> Self {
        Self {
            entries: entries.into_iter().map(|entry| (entry.id, entry)).collect(),
            table_hash_like_cpp: table_hash,
        }
    }

    pub fn table_hash_like_cpp(&self) -> Option<u32> {
        self.table_hash_like_cpp
    }

    /// Load the WDC4 base and retain its C++ `DB2StorageBase::GetTableHash`.
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        let path = Path::new(data_dir)
            .join("dbc")
            .join(locale)
            .join("SkillLineXTraitTree.db2");
        let reader = Wdc4Reader::open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let table_hash = reader.table_hash();
        let entries = reader
            .iter_records()
            .map(|(id, idx)| SkillLineXTraitTreeEntry {
                id,
                skill_line_id: reader.get_field_u32(idx, 1),
                trait_tree_id: reader.get_field_i32(idx, 2),
                order_index: reader.get_field_i32(idx, 3),
            })
            .collect::<Vec<_>>();
        let store = Self::from_entries_with_table_hash_like_cpp(entries, Some(table_hash));
        info!(
            rows = store.len(),
            table_hash, "Loaded SkillLineXTraitTree.db2"
        );
        Ok(store)
    }

    pub fn get(&self, id: u32) -> Option<&SkillLineXTraitTreeEntry> {
        self.entries.get(&id)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Apply official and custom SQL overlays in C++ precedence order.
    pub fn apply_hotfix_overlays_like_cpp(
        mut self,
        official: impl IntoIterator<Item = SkillLineXTraitTreeEntry>,
        custom: impl IntoIterator<Item = SkillLineXTraitTreeEntry>,
    ) -> Self {
        for entry in official {
            self.entries.insert(entry.id, entry);
        }
        for entry in custom {
            self.entries.insert(entry.id, entry);
        }
        self
    }

    /// Apply SQL overlays and the final C++ `RecordRemoved` pass.
    pub fn apply_hotfix_overlays_and_removals_like_cpp(
        mut self,
        official: impl IntoIterator<Item = SkillLineXTraitTreeEntry>,
        custom: impl IntoIterator<Item = SkillLineXTraitTreeEntry>,
        removals: &Db2HotfixRemovalStoreLikeCpp,
    ) -> Result<Self> {
        self = self.apply_hotfix_overlays_like_cpp(official, custom);
        let table_hash = self
            .table_hash_like_cpp
            .context("SkillLineXTraitTree.db2 is missing its WDC4 table hash")?;
        self.entries.retain(|record_id, _| {
            i32::try_from(*record_id)
                .map(|id| !removals.contains_like_cpp(table_hash, id))
                .unwrap_or(true)
        });
        Ok(self)
    }
}

impl FromEntries<SkillLineXTraitTreeEntry> for SkillLineXTraitTreeStore {
    fn from_entries(entries: impl IntoIterator<Item = SkillLineXTraitTreeEntry>) -> Self {
        Self::from_entries(entries)
    }

    fn len(&self) -> usize {
        self.len()
    }
}

/// Hydrated WDC4 SkillLine payload plus the exact identities and
/// authorization fields visible through C++ `sSkillLineStore.LookupEntry`.
///
/// SQL overlays hydrate the category/parent pair needed for exact
/// primary-profession classification, but do not manufacture the remaining
/// payload fields. Startup foreign-key validation can still use the same
/// effective record authority as C++.
pub struct SkillLineStore {
    entries: HashMap<u32, SkillLineEntry>,
    effective_record_ids_like_cpp: HashSet<u32>,
    acquisition_fields_by_effective_record_like_cpp:
        BTreeMap<u32, SkillLineAcquisitionFieldsLikeCpp>,
    table_hash_like_cpp: Option<u32>,
}

impl SkillLineStore {
    pub fn from_entries(entries: impl IntoIterator<Item = SkillLineEntry>) -> Self {
        let entries: HashMap<_, _> = entries.into_iter().map(|entry| (entry.id, entry)).collect();
        let effective_record_ids_like_cpp = entries.keys().copied().collect();
        let acquisition_fields_by_effective_record_like_cpp = entries
            .iter()
            .map(|(id, entry)| {
                (
                    *id,
                    SkillLineAcquisitionFieldsLikeCpp {
                        category_id: entry.category_id,
                        parent_skill_line_id: entry.parent_skill_line_id,
                        parent_tier_index: entry.parent_tier_index,
                    },
                )
            })
            .collect();
        Self {
            entries,
            effective_record_ids_like_cpp,
            acquisition_fields_by_effective_record_like_cpp,
            table_hash_like_cpp: None,
        }
    }

    /// Constructs the same split authority produced by
    /// `load_effective_like_cpp`: hydrated payload can be a strict subset or
    /// superset of the final effective IDs after SQL overlays and removals.
    pub fn from_hydrated_entries_and_effective_ids_like_cpp(
        entries: impl IntoIterator<Item = SkillLineEntry>,
        effective_record_ids_like_cpp: impl IntoIterator<Item = u32>,
    ) -> Self {
        let mut store = Self::from_entries(entries);
        store.effective_record_ids_like_cpp = effective_record_ids_like_cpp.into_iter().collect();
        let effective_record_ids_like_cpp = &store.effective_record_ids_like_cpp;
        store
            .acquisition_fields_by_effective_record_like_cpp
            .retain(|record_id, _| effective_record_ids_like_cpp.contains(record_id));
        store
    }

    pub fn get(&self, id: u32) -> Option<&SkillLineEntry> {
        self.entries.get(&id)
    }

    pub fn contains_effective_record_like_cpp(&self, id: u32) -> bool {
        self.effective_record_ids_like_cpp.contains(&id)
    }

    /// Effective acquisition payload used by `Player::SetSkill` and
    /// `IsPrimaryProfessionSkill`.
    pub fn acquisition_payload_like_cpp(&self, id: u32) -> SkillLineAcquisitionPayloadLikeCpp {
        if !self.contains_effective_record_like_cpp(id) {
            return SkillLineAcquisitionPayloadLikeCpp::Absent;
        }

        self.acquisition_fields_by_effective_record_like_cpp
            .get(&id)
            .copied()
            .map(SkillLineAcquisitionPayloadLikeCpp::Complete)
            .unwrap_or(SkillLineAcquisitionPayloadLikeCpp::Incomplete)
    }

    /// Whether every final effective `SkillLine` identity has the payload
    /// required to project acquisition without guessing.
    pub fn has_complete_acquisition_payload_like_cpp(&self) -> bool {
        self.acquisition_fields_by_effective_record_like_cpp.len()
            == self.effective_record_ids_like_cpp.len()
    }

    /// C++ `DB2Manager::GetSkillLinesForParentSkill`, projected to the
    /// acquisition payload and ordered by final `RecordID`.
    ///
    /// An effective identity whose final parent payload is not hydrated is
    /// returned as [`SkillLineAcquisitionPayloadLikeCpp::Incomplete`] for
    /// every parent query. Rust cannot prove that such a record is not one of
    /// C++'s children, so silently filtering it out would turn missing
    /// authority into a deterministic (and potentially incomplete)
    /// `Player::SetSkill` projection.
    pub fn acquisition_children_for_parent_like_cpp(
        &self,
        parent_skill_line_id: u32,
    ) -> impl Iterator<Item = (u32, SkillLineAcquisitionPayloadLikeCpp)> {
        let mut children_or_indeterminate = self
            .effective_record_ids_like_cpp
            .iter()
            .copied()
            .filter_map(
                |record_id| match self.acquisition_payload_like_cpp(record_id) {
                    SkillLineAcquisitionPayloadLikeCpp::Complete(fields)
                        if fields.parent_skill_line_id == parent_skill_line_id =>
                    {
                        Some((
                            record_id,
                            SkillLineAcquisitionPayloadLikeCpp::Complete(fields),
                        ))
                    }
                    SkillLineAcquisitionPayloadLikeCpp::Incomplete => {
                        Some((record_id, SkillLineAcquisitionPayloadLikeCpp::Incomplete))
                    }
                    SkillLineAcquisitionPayloadLikeCpp::Absent
                    | SkillLineAcquisitionPayloadLikeCpp::Complete(_) => None,
                },
            )
            .collect::<Vec<_>>();
        children_or_indeterminate.sort_unstable_by_key(|(record_id, _)| *record_id);
        children_or_indeterminate.into_iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn effective_record_count_like_cpp(&self) -> usize {
        self.effective_record_ids_like_cpp.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn table_hash_like_cpp(&self) -> Option<u32> {
        self.table_hash_like_cpp
    }
}
