// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! DB2 file loaders for glyph, journal, PvP talent, skill-line, and talent stores.

use super::*;

impl GlyphBindableSpellStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "GlyphBindableSpell.db2", |id, idx, r| {
            GlyphBindableSpellEntry {
                id,
                spell_id: r.get_field_i32(idx, 0),
                glyph_properties_id: r.get_relationship_id(idx).unwrap_or(0),
            }
        })
    }
}

impl GlyphPropertiesStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "GlyphProperties.db2", |id, idx, r| {
            GlyphPropertiesEntry {
                id,
                spell_id: r.get_field_u32(idx, 0),
                glyph_type: r.get_field_u8(idx, 1),
                glyph_exclusive_category_id: r.get_field_u8(idx, 2),
                spell_icon_file_data_id: r.get_field_i32(idx, 3),
                glyph_slot_flags: r.get_field_u32(idx, 4),
            }
        })
    }
}

impl GlyphRequiredSpecStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "GlyphRequiredSpec.db2", |id, idx, r| {
            GlyphRequiredSpecEntry {
                id,
                chr_specialization_id: r.get_field_u16(idx, 0),
                glyph_properties_id: r.get_relationship_id(idx).unwrap_or(0),
            }
        })
    }
}

impl GlyphSlotStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "GlyphSlot.db2", |id, idx, r| {
            GlyphSlotEntry {
                id,
                tooltip: r.get_field_i32(idx, 0),
                slot_type: r.get_field_u32(idx, 1),
            }
        })
    }
}

impl JournalEncounterStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "JournalEncounter.db2", |id, idx, r| {
            JournalEncounterEntry {
                id,
                name: r.get_field_string(idx, 0),
                description: r.get_field_string(idx, 1),
                map: f32_array::<2>(r, idx, 2),
                journal_instance_id: r.get_field_u16(idx, 3),
                order_index: r.get_field_u32(idx, 4),
                first_section_id: r.get_field_u16(idx, 5),
                ui_map_id: r.get_field_u16(idx, 6),
                map_display_condition_id: r.get_field_u32(idx, 7),
                flags: r.get_field_i32(idx, 8),
                difficulty_mask: r.get_field_i8(idx, 9),
            }
        })
    }
}

impl JournalEncounterSectionStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "JournalEncounterSection.db2",
            |id, idx, r| JournalEncounterSectionEntry {
                id,
                title: r.get_field_string(idx, 0),
                body_text: r.get_field_string(idx, 1),
                journal_encounter_id: r.get_field_u16(idx, 2),
                order_index: r.get_field_u8(idx, 3),
                parent_section_id: r.get_field_u16(idx, 4),
                first_child_section_id: r.get_field_u16(idx, 5),
                next_sibling_section_id: r.get_field_u16(idx, 6),
                section_type: r.get_field_u8(idx, 7),
                icon_creature_display_info_id: r.get_field_u32(idx, 8),
                ui_model_scene_id: r.get_field_i32(idx, 9),
                spell_id: r.get_field_i32(idx, 10),
                icon_file_data_id: r.get_field_i32(idx, 11),
                flags: r.get_field_i32(idx, 12),
                icon_flags: r.get_field_i32(idx, 13),
                difficulty_mask: r.get_field_i8(idx, 14),
            },
        )
    }
}

impl JournalInstanceStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "JournalInstance.db2", |id, idx, r| {
            JournalInstanceEntry {
                id,
                name: r.get_field_string(idx, 0),
                description: r.get_field_string(idx, 1),
                map_id: r.get_field_u16(idx, 3),
                background_file_data_id: r.get_field_i32(idx, 4),
                button_file_data_id: r.get_field_i32(idx, 5),
                button_small_file_data_id: r.get_field_i32(idx, 6),
                lore_file_data_id: r.get_field_i32(idx, 7),
                flags: r.get_field_i32(idx, 8),
                area_id: r.get_field_u16(idx, 9),
            }
        })
    }
}

impl JournalTierStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "JournalTier.db2", |id, idx, r| {
            JournalTierEntry {
                id,
                name: r.get_field_string(idx, 0),
            }
        })
    }
}

impl PvpSeasonStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PvpSeason.db2", |id, idx, r| {
            PvpSeasonEntry {
                id,
                milestone_season: r.get_field_i32(idx, 0),
                alliance_achievement_id: r.get_field_i32(idx, 1),
                horde_achievement_id: r.get_field_i32(idx, 2),
            }
        })
    }
}

impl PvpTalentStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PvpTalent.db2", |id, idx, r| {
            PvpTalentEntry {
                id,
                description: r.get_field_string(idx, 0),
                spec_id: r.get_relationship_id(idx).unwrap_or(0),
                spell_id: r.get_field_i32(idx, 3),
                overrides_spell_id: r.get_field_i32(idx, 4),
                flags: r.get_field_i32(idx, 5),
                action_bar_spell_id: r.get_field_i32(idx, 6),
                pvp_talent_category_id: r.get_field_i32(idx, 7),
                level_required: r.get_field_i32(idx, 8),
            }
        })
    }
}

impl PvpTalentCategoryStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PvpTalentCategory.db2", |id, idx, r| {
            PvpTalentCategoryEntry {
                id,
                talent_slot_mask: r.get_field_u8(idx, 0),
            }
        })
    }
}

impl PvpTalentSlotUnlockStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PvpTalentSlotUnlock.db2", |id, idx, r| {
            PvpTalentSlotUnlockEntry {
                id,
                slot: r.get_field_i8(idx, 0),
                level_required: r.get_field_i32(idx, 1),
                death_knight_level_required: r.get_field_i32(idx, 2),
                demon_hunter_level_required: r.get_field_i32(idx, 3),
            }
        })
    }
}

impl PvpTierStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PvpTier.db2", |id, idx, r| PvpTierEntry {
            id,
            name: r.get_field_string(idx, 0),
            min_rating: r.get_field_i16(idx, 1),
            max_rating: r.get_field_i16(idx, 2),
            prev_tier: r.get_field_i32(idx, 3),
            next_tier: r.get_field_i32(idx, 4),
            bracket_id: r.get_relationship_id(idx).unwrap_or(0) as u8,
            rank: r.get_field_u8(idx, 6),
            rank_icon_file_data_id: r.get_field_i32(idx, 7),
        })
    }
}

impl SkillLineStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        let path = Path::new(data_dir)
            .join("dbc")
            .join(locale)
            .join("SkillLine.db2");
        let reader = Wdc4Reader::open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let table_hash = reader.table_hash();
        let mut entries = Vec::with_capacity(reader.total_count());
        for (id, idx) in reader.iter_records() {
            entries.push(skill_line_entry_from_wdc4_like_cpp(id, idx, &reader));
        }

        let mut store = Self::from_entries(entries);
        store.table_hash_like_cpp = Some(table_hash);
        info!("Loaded {} rows from {}", store.len(), path.display());
        Ok(store)
    }

    /// Loads the direct-record authority C++ exposes through
    /// `sSkillLineStore.LookupEntry`.
    ///
    /// Full payload hydration remains the WDC4 subset above. The category,
    /// parent, and parent-tier fields needed for acquisition authorization are
    /// overlaid exactly, including collisions with WDC4 records. Identity and
    /// acquisition-payload composition follow C++ `DB2StorageBase::LoadFromDB` and
    /// `DB2Manager::LoadHotfixData`: DB2, official SQL, custom SQL, then final
    /// record removals.
    pub fn apply_hotfix_overlays_like_cpp(
        mut self,
        official_overlays: impl IntoIterator<Item = SkillLineHotfixOverlayLikeCpp>,
        custom_overlays: impl IntoIterator<Item = SkillLineHotfixOverlayLikeCpp>,
        removed_records: &Db2HotfixRemovalStoreLikeCpp,
    ) -> Result<Self> {
        let table_hash = self
            .table_hash_like_cpp
            .context("SkillLine.db2 is missing its WDC4 table hash")?;
        let official_overlays = official_overlays
            .into_iter()
            .map(|overlay| classify_skill_line_hotfix_overlay_like_cpp(overlay, true))
            .collect::<Vec<_>>();
        let custom_overlays = custom_overlays
            .into_iter()
            .map(|overlay| classify_skill_line_hotfix_overlay_like_cpp(overlay, false))
            .collect::<Vec<_>>();
        self.effective_record_ids_like_cpp = compose_effective_skill_line_ids_like_cpp(
            self.entries.keys().copied(),
            official_overlays.iter().map(|(id, _)| *id),
            custom_overlays.iter().map(|(id, _)| *id),
            table_hash,
            removed_records,
        );
        self.acquisition_fields_by_effective_record_like_cpp =
            compose_effective_skill_line_acquisition_payloads_like_cpp(
                std::mem::take(&mut self.acquisition_fields_by_effective_record_like_cpp),
                official_overlays,
                custom_overlays,
                &self.effective_record_ids_like_cpp,
            );
        Ok(self)
    }

    /// C++ `Player::GetProfessionSkillForExp`.
    pub fn profession_skill_for_exp_like_cpp(&self, skill_id: u32, mut expansion: i32) -> u32 {
        const SKILL_CATEGORY_SECONDARY_LIKE_CPP: i8 = 9;
        const SKILL_CATEGORY_PROFESSION_LIKE_CPP: i8 = 11;
        const CURRENT_EXPANSION_LIKE_CPP: i32 = 2;
        const BASE_PARENT_TIER_INDEX_LIKE_CPP: i32 = 4;

        let SkillLineAcquisitionPayloadLikeCpp::Complete(skill) =
            self.acquisition_payload_like_cpp(skill_id)
        else {
            return 0;
        };
        if skill.parent_skill_line_id != 0
            || !matches!(
                skill.category_id,
                SKILL_CATEGORY_PROFESSION_LIKE_CPP | SKILL_CATEGORY_SECONDARY_LIKE_CPP
            )
        {
            return 0;
        }

        if expansion < 0 {
            expansion = CURRENT_EXPANSION_LIKE_CPP;
        }

        self.acquisition_fields_by_effective_record_like_cpp
            .iter()
            .find(|(_, child)| {
                child.parent_skill_line_id == skill_id
                    && child
                        .parent_tier_index
                        .checked_sub(BASE_PARENT_TIER_INDEX_LIKE_CPP)
                        == Some(expansion)
            })
            .map(|(child_id, _)| *child_id)
            .unwrap_or(0)
    }

    /// C++ `DB2Manager::GetSkillLinesForParentSkill` (`Player.cpp:5582-5584`):
    /// returns every effective child `SkillLine.ID` whose `ParentSkillLineID == parent_skill_id`,
    /// sorted ascending for deterministic traversal.
    #[must_use]
    pub fn child_skill_line_ids_like_cpp(&self, parent_skill_id: u32) -> Vec<u32> {
        if parent_skill_id == 0 {
            return Vec::new();
        }
        let mut children: Vec<u32> = self
            .acquisition_fields_by_effective_record_like_cpp
            .iter()
            .filter_map(|(&child_id, fields)| {
                (fields.parent_skill_line_id == parent_skill_id).then_some(child_id)
            })
            .collect();
        children.sort_unstable();
        children
    }

    /// Classifies an effective `SkillLine` using C++
    /// `IsPrimaryProfessionSkill`.
    ///
    /// `None` deliberately identifies an effective SQL/DB2 identity whose
    /// category/parent payload Rust has not hydrated. Production SQL overlays
    /// load that exact pair in official-then-custom order, including WDC4
    /// collisions. A genuinely absent ID returns `Some(false)`, matching
    /// C++'s failed `LookupEntry`; callers making an authorization decision
    /// must fail closed only for the effective-but-unhydrated case.
    pub fn is_primary_profession_skill_like_cpp(&self, skill_id: u32) -> Option<bool> {
        const SKILL_CATEGORY_PROFESSION_LIKE_CPP: i8 = 11;

        match self.acquisition_payload_like_cpp(skill_id) {
            SkillLineAcquisitionPayloadLikeCpp::Absent => Some(false),
            SkillLineAcquisitionPayloadLikeCpp::Incomplete => None,
            SkillLineAcquisitionPayloadLikeCpp::Complete(fields) => Some(
                fields.category_id == SKILL_CATEGORY_PROFESSION_LIKE_CPP
                    && fields.parent_skill_line_id == 0,
            ),
        }
    }
}

impl SkillLineXTraitTreeStore {
    pub fn iter(&self) -> impl Iterator<Item = &SkillLineXTraitTreeEntry> {
        self.entries.values()
    }
}

impl TalentStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "Talent.db2", |id, idx, r| TalentEntry {
            id,
            description: r.get_field_string(idx, 0),
            tier_id: r.get_field_u8(idx, 1),
            flags: r.get_field_u8(idx, 2),
            column_index: r.get_field_u8(idx, 3),
            tab_id: r.get_field_u16(idx, 4),
            class_id: r.get_field_u8(idx, 5),
            spec_id: r.get_field_u16(idx, 6),
            spell_id: r.get_field_i32(idx, 7),
            overrides_spell_id: r.get_field_i32(idx, 8),
            required_spell_id: r.get_field_i32(idx, 9),
            category_mask: std::array::from_fn(|i| r.get_array_element(idx, 10, i, 32) as i32),
            spell_rank: std::array::from_fn(|i| r.get_array_element(idx, 11, i, 32) as i32),
            prereq_talent: std::array::from_fn(|i| r.get_array_element(idx, 12, i, 32) as i32),
            prereq_rank: std::array::from_fn(|i| r.get_array_element(idx, 13, i, 32) as i32),
        })
    }

    pub fn talent_spell_ids_like_cpp(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.values().flat_map(|entry| {
            entry
                .spell_rank
                .iter()
                .filter_map(|spell_rank| u32::try_from(*spell_rank).ok())
                .filter(|spell_rank| *spell_rank != 0)
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &TalentEntry> {
        self.entries.values()
    }
}

impl TalentTabStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "TalentTab.db2", |id, idx, r| {
            TalentTabEntry {
                id,
                name: r.get_field_string(idx, 0),
                background_file: r.get_field_string(idx, 1),
                order_index: r.get_field_i32(idx, 2),
                race_mask: r.get_field_i32(idx, 3),
                class_mask: r.get_field_i32(idx, 4),
                pet_talent_mask: r.get_field_i32(idx, 5),
                spell_icon_id: r.get_field_i32(idx, 6),
            }
        })
    }
}

fn skill_line_entry_from_wdc4_like_cpp(
    id: u32,
    record_idx: usize,
    reader: &Wdc4Reader,
) -> SkillLineEntry {
    SkillLineEntry {
        id,
        display_name: reader.get_field_string(record_idx, 0),
        alternate_verb: reader.get_field_string(record_idx, 1),
        description: reader.get_field_string(record_idx, 2),
        horde_display_name: reader.get_field_string(record_idx, 3),
        override_source_info_display_name: reader.get_field_string(record_idx, 4),
        category_id: reader.get_field_i8(record_idx, 6),
        spell_icon_file_id: reader.get_field_i32(record_idx, 7),
        can_link: reader.get_field_i8(record_idx, 8),
        parent_skill_line_id: reader.get_field_u32(record_idx, 9),
        parent_tier_index: reader.get_field_i32(record_idx, 10),
        flags: reader.get_field_u16(record_idx, 11),
        spell_book_spell_id: reader.get_field_i32(record_idx, 12),
    }
}

fn classify_skill_line_hotfix_overlay_like_cpp(
    overlay: SkillLineHotfixOverlayLikeCpp,
    official: bool,
) -> (u32, Option<SkillLineAcquisitionFieldsLikeCpp>) {
    let acquisition_fields = match (
        i8::try_from(overlay.category_id),
        u32::try_from(overlay.parent_skill_line_id),
        i32::try_from(overlay.parent_tier_index),
    ) {
        (Ok(category_id), Ok(parent_skill_line_id), Ok(parent_tier_index)) => {
            Some(SkillLineAcquisitionFieldsLikeCpp {
                category_id,
                parent_skill_line_id,
                parent_tier_index,
            })
        }
        _ => {
            warn!(
                record_id = overlay.id,
                category_id = overlay.category_id,
                parent_skill_line_id = overlay.parent_skill_line_id,
                parent_tier_index = overlay.parent_tier_index,
                official,
                "SkillLine SQL overlay has an out-of-domain acquisition payload; retaining its \
                 effective identity as incomplete"
            );
            None
        }
    };
    (overlay.id, acquisition_fields)
}

pub(super) fn compose_effective_skill_line_ids_like_cpp(
    base_ids: impl IntoIterator<Item = u32>,
    official_overlay_ids: impl IntoIterator<Item = u32>,
    custom_overlay_ids: impl IntoIterator<Item = u32>,
    table_hash: u32,
    removed_records: &Db2HotfixRemovalStoreLikeCpp,
) -> HashSet<u32> {
    let mut effective_ids: HashSet<_> = base_ids.into_iter().collect();
    effective_ids.extend(official_overlay_ids);
    effective_ids.extend(custom_overlay_ids);
    effective_ids
        .retain(|record_id| !removed_records.contains_like_cpp(table_hash, *record_id as i32));
    effective_ids
}

#[cfg(test)]
pub(super) fn compose_effective_skill_line_acquisition_fields_like_cpp(
    base_fields: impl IntoIterator<Item = (u32, SkillLineAcquisitionFieldsLikeCpp)>,
    official_overlays: impl IntoIterator<Item = (u32, SkillLineAcquisitionFieldsLikeCpp)>,
    custom_overlays: impl IntoIterator<Item = (u32, SkillLineAcquisitionFieldsLikeCpp)>,
    effective_ids: &HashSet<u32>,
) -> BTreeMap<u32, SkillLineAcquisitionFieldsLikeCpp> {
    compose_effective_skill_line_acquisition_payloads_like_cpp(
        base_fields,
        official_overlays
            .into_iter()
            .map(|(record_id, fields)| (record_id, Some(fields))),
        custom_overlays
            .into_iter()
            .map(|(record_id, fields)| (record_id, Some(fields))),
        effective_ids,
    )
}

pub(super) fn compose_effective_skill_line_acquisition_payloads_like_cpp(
    base_fields: impl IntoIterator<Item = (u32, SkillLineAcquisitionFieldsLikeCpp)>,
    official_overlays: impl IntoIterator<Item = (u32, Option<SkillLineAcquisitionFieldsLikeCpp>)>,
    custom_overlays: impl IntoIterator<Item = (u32, Option<SkillLineAcquisitionFieldsLikeCpp>)>,
    effective_ids: &HashSet<u32>,
) -> BTreeMap<u32, SkillLineAcquisitionFieldsLikeCpp> {
    let mut payloads: BTreeMap<_, _> = base_fields
        .into_iter()
        .map(|(record_id, fields)| (record_id, Some(fields)))
        .collect();
    payloads.extend(official_overlays);
    payloads.extend(custom_overlays);
    payloads
        .into_iter()
        .filter_map(|(record_id, fields)| {
            effective_ids
                .contains(&record_id)
                .then_some(fields)
                .flatten()
                .map(|fields| (record_id, fields))
        })
        .collect()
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

    let store = S::from_entries(entries);
    info!("Loaded {} rows from {}", store.len(), path.display());
    Ok(store)
}

fn f32_array<const N: usize>(reader: &Wdc4Reader, record_idx: usize, field: usize) -> [f32; N] {
    std::array::from_fn(|i| f32::from_bits(reader.get_array_element(record_idx, field, i, 32)))
}

pub(super) trait FromEntries<T> {
    fn from_entries(entries: impl IntoIterator<Item = T>) -> Self;
    fn len(&self) -> usize;
}

macro_rules! impl_from_entries {
    ($store:ident, $entry:ty) => {
        impl FromEntries<$entry> for $store {
            fn from_entries(entries: impl IntoIterator<Item = $entry>) -> Self {
                Self::from_entries(entries)
            }

            fn len(&self) -> usize {
                self.len()
            }
        }
    };
}

impl_from_entries!(GlyphBindableSpellStore, GlyphBindableSpellEntry);
impl_from_entries!(GlyphPropertiesStore, GlyphPropertiesEntry);
impl_from_entries!(GlyphRequiredSpecStore, GlyphRequiredSpecEntry);
impl_from_entries!(GlyphSlotStore, GlyphSlotEntry);
impl_from_entries!(JournalEncounterStore, JournalEncounterEntry);
impl_from_entries!(JournalEncounterSectionStore, JournalEncounterSectionEntry);
impl_from_entries!(JournalInstanceStore, JournalInstanceEntry);
impl_from_entries!(JournalTierStore, JournalTierEntry);
impl_from_entries!(PvpSeasonStore, PvpSeasonEntry);
impl_from_entries!(PvpTalentStore, PvpTalentEntry);
impl_from_entries!(PvpTalentCategoryStore, PvpTalentCategoryEntry);
impl_from_entries!(PvpTalentSlotUnlockStore, PvpTalentSlotUnlockEntry);
impl_from_entries!(PvpTierStore, PvpTierEntry);
impl_from_entries!(TalentStore, TalentEntry);
impl_from_entries!(TalentTabStore, TalentTabEntry);
