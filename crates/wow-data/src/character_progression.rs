//! Character, class, race, customization and power DB2 readers.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use tracing::info;

use crate::wdc4::Wdc4Reader;

mod loaders;
use self::loaders::{f32_field, load_store};

#[cfg(test)]
#[path = "character_progression/loadout_tests.rs"]
mod loadout_tests;

#[derive(Debug, Clone, PartialEq)]
pub struct BarberShopStyleEntry {
    pub id: u32,
    pub display_name: String,
    pub description: String,
    pub style_type: u8,
    pub cost_modifier: f32,
    pub race: u8,
    pub sex: u8,
    pub data: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharTitlesEntry {
    pub id: u32,
    pub name: String,
    pub name1: String,
    pub mask_id: i16,
    pub flags: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterLoadoutEntry {
    pub id: u32,
    pub race_mask: i64,
    pub chr_class_id: i8,
    pub purpose: i32,
    pub item_context: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterLoadoutItemEntry {
    pub id: u32,
    pub character_loadout_id: u32,
    pub item_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrClassUiDisplayEntry {
    pub id: u32,
    pub chr_classes_id: u8,
    pub adv_guide_player_condition_id: u32,
    pub splash_player_condition_id: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChrClassesEntry {
    pub id: u32,
    pub name: String,
    pub filename: String,
    pub name_male: String,
    pub name_female: String,
    pub pet_name_token: String,
    pub create_screen_file_data_id: u32,
    pub select_screen_file_data_id: u32,
    pub icon_file_data_id: u32,
    pub low_res_screen_file_data_id: u32,
    pub flags: i32,
    pub starting_level: i32,
    pub armor_type_mask: u32,
    pub cinematic_sequence_id: u16,
    pub default_spec: u16,
    pub has_strength_attack_bonus: u8,
    pub primary_stat_priority: u8,
    pub display_power: u8,
    pub ranged_attack_power_per_agility: u8,
    pub attack_power_per_agility: u8,
    pub attack_power_per_strength: u8,
    pub spell_class_set: u8,
    pub roles_mask: u8,
    pub damage_bonus_stat: u8,
    pub has_relic_slot: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrClassesXPowerTypesEntry {
    pub id: u32,
    pub power_type: i8,
    pub class_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrCustomizationChoiceEntry {
    pub id: u32,
    pub name: String,
    pub chr_customization_option_id: u32,
    pub chr_customization_req_id: i32,
    pub chr_customization_vis_req_id: i32,
    pub sort_order: u16,
    pub ui_order_index: u16,
    pub flags: i32,
    pub added_in_patch: i32,
    pub sound_kit_id: i32,
    pub swatch_color: [i32; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChrCustomizationDisplayInfoEntry {
    pub id: u32,
    pub shapeshift_form_id: i32,
    pub display_id: i32,
    pub barber_shop_min_camera_distance: f32,
    pub barber_shop_height_offset: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrCustomizationElementEntry {
    pub id: u32,
    pub chr_customization_choice_id: i32,
    pub related_chr_customization_choice_id: i32,
    pub chr_customization_geoset_id: i32,
    pub chr_customization_skinned_model_id: i32,
    pub chr_customization_material_id: i32,
    pub chr_customization_bone_set_id: i32,
    pub chr_customization_cond_model_id: i32,
    pub chr_customization_display_info_id: i32,
    pub chr_cust_item_geo_modify_id: i32,
    pub chr_customization_voice_id: i32,
    pub anim_kit_id: i32,
    pub particle_color_id: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChrCustomizationOptionEntry {
    pub id: u32,
    pub name: String,
    pub secondary_id: u16,
    pub flags: i32,
    pub chr_model_id: u32,
    pub sort_index: i32,
    pub chr_customization_category_id: i32,
    pub option_type: i32,
    pub barber_shop_cost_modifier: f32,
    pub chr_customization_id: i32,
    pub chr_customization_req_id: i32,
    pub ui_order_index: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrCustomizationReqEntry {
    pub id: u32,
    pub race_mask: i64,
    pub req_source: String,
    pub flags: i32,
    pub class_mask: i32,
    pub achievement_id: i32,
    pub quest_id: i32,
    pub override_archive: i32,
    pub item_modified_appearance_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrCustomizationReqChoiceEntry {
    pub id: u32,
    pub chr_customization_choice_id: i32,
    pub chr_customization_req_id: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChrModelEntry {
    pub id: u32,
    pub face_customization_offset: [f32; 3],
    pub customize_offset: [f32; 3],
    pub sex: i8,
    pub display_id: i32,
    pub char_component_texture_layout_id: i32,
    pub flags: i32,
    pub skeleton_file_data_id: i32,
    pub model_fallback_chr_model_id: i32,
    pub texture_fallback_chr_model_id: i32,
    pub helm_vis_fallback_chr_model_id: i32,
    pub customize_scale: f32,
    pub customize_facing: f32,
    pub camera_distance_offset: f32,
    pub barber_shop_camera_offset_scale: f32,
    pub barber_shop_camera_height_offset_scale: f32,
    pub barber_shop_camera_rotation_offset: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChrRaceXChrModelEntry {
    pub id: u32,
    pub chr_races_id: u32,
    pub chr_model_id: i32,
    pub sex: i32,
    pub allowed_transmog_slots: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChrRacesEntry {
    pub id: u32,
    pub client_prefix: String,
    pub client_file_string: String,
    pub name: String,
    pub flags: i32,
    pub male_display_id: u32,
    pub female_display_id: u32,
    pub high_res_male_display_id: u32,
    pub high_res_female_display_id: u32,
    pub res_sickness_spell_id: i32,
    pub splash_sound_id: i32,
    pub create_screen_file_data_id: i32,
    pub select_screen_file_data_id: i32,
    pub low_res_screen_file_data_id: i32,
    pub altered_form_start_visual_kit_id: [u32; 3],
    pub altered_form_finish_visual_kit_id: [u32; 3],
    pub heritage_armor_achievement_id: i32,
    pub starting_level: i32,
    pub ui_display_order: i32,
    pub playable_race_bit: i32,
    pub female_skeleton_file_data_id: i32,
    pub male_skeleton_file_data_id: i32,
    pub helmet_anim_scaling_race_id: i32,
    pub transmogrify_disabled_slot_mask: i32,
    pub faction_id: i16,
    pub cinematic_sequence_id: i16,
    pub base_language: i8,
    pub creature_type: i8,
    pub alliance: i8,
    pub race_related: i8,
    pub unaltered_visual_race_id: i8,
    pub default_class_id: i8,
    pub neutral_race_id: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameGenEntry {
    pub id: u32,
    pub name: String,
    pub race_id: u8,
    pub sex: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerDisplayEntry {
    pub id: u32,
    pub global_string_base_tag: String,
    pub actual_type: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PowerTypeEntry {
    pub id: u32,
    pub name_global_string_tag: String,
    pub cost_global_string_tag: String,
    pub power_type_enum: i8,
    pub min_power: i32,
    pub max_base_power: i32,
    pub center_power: i32,
    pub default_power: i32,
    pub display_modifier: i32,
    pub regen_interrupt_time_ms: i32,
    pub regen_peace: f32,
    pub regen_combat: f32,
    pub flags: i16,
}

/// C++ `PowerTypeFlags::UseRegenInterrupt` (`DBCEnums.h:1796-1810`).
pub const POWER_TYPE_FLAG_USE_REGEN_INTERRUPT_LIKE_CPP: i16 = 0x0002;

/// C++ `Creature::UpdateLevelDependantStats` power seed after
/// `SetCreateMana`, `SetStatPctModifier`, `SetPowerType`, and the
/// `PowerTypeEntry` default/full-power branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatureInitialPowerLikeCpp {
    pub max_power: i32,
    pub power: i32,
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

db2_store!(BarberShopStyleStore, BarberShopStyleEntry);
db2_store!(CharTitlesStore, CharTitlesEntry);
db2_store!(CharacterLoadoutStore, CharacterLoadoutEntry);
db2_store!(CharacterLoadoutItemStore, CharacterLoadoutItemEntry);
db2_store!(ChrClassUiDisplayStore, ChrClassUiDisplayEntry);
db2_store!(ChrClassesStore, ChrClassesEntry);
db2_store!(ChrClassesXPowerTypesStore, ChrClassesXPowerTypesEntry);
db2_store!(ChrCustomizationChoiceStore, ChrCustomizationChoiceEntry);
db2_store!(
    ChrCustomizationDisplayInfoStore,
    ChrCustomizationDisplayInfoEntry
);
db2_store!(ChrCustomizationElementStore, ChrCustomizationElementEntry);
db2_store!(ChrCustomizationOptionStore, ChrCustomizationOptionEntry);
db2_store!(ChrCustomizationReqStore, ChrCustomizationReqEntry);
db2_store!(
    ChrCustomizationReqChoiceStore,
    ChrCustomizationReqChoiceEntry
);
db2_store!(ChrModelStore, ChrModelEntry);
db2_store!(ChrRaceXChrModelStore, ChrRaceXChrModelEntry);

pub struct ChrRacesStore {
    entries: HashMap<u32, ChrRacesEntry>,
    /// Optional `NameGen.db2` entries indexed by `(race_id, sex)` (`DB2Stores.cpp:2409`).
    name_gen: HashMap<(u8, u8), Vec<String>>,
    /// Optional `gt/BarberShopCostBase.txt` cost table indexed by 1-based player level (`Player.cpp:25433`).
    barber_shop_cost_base: HashMap<u8, f32>,
    /// Optional `ChrCustomizationOption.db2` `BarberShopCostModifier` indexed by option ID (`Player.cpp:25446`).
    barber_option_cost_modifiers: HashMap<i32, f32>,
}

impl ChrRacesStore {
    pub fn from_entries(entries: impl IntoIterator<Item = ChrRacesEntry>) -> Self {
        Self {
            entries: entries.into_iter().map(|entry| (entry.id, entry)).collect(),
            name_gen: HashMap::new(),
            barber_shop_cost_base: HashMap::new(),
            barber_option_cost_modifiers: HashMap::new(),
        }
    }

    pub fn get(&self, id: u32) -> Option<&ChrRacesEntry> {
        self.entries.get(&id)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn insert_name_gen_entry_like_cpp(
        &mut self,
        race_id: u8,
        sex: u8,
        name: impl Into<String>,
    ) {
        self.name_gen
            .entry((race_id, sex))
            .or_default()
            .push(name.into());
    }

    pub fn has_name_gen_entries_like_cpp(&self) -> bool {
        !self.name_gen.is_empty()
    }

    /// C++ `DB2Manager::GetNameGenEntry(uint8 race, uint8 gender)` (`DB2Stores.cpp:2409-2420`).
    #[must_use]
    pub fn random_name_gen_entry_like_cpp(
        &self,
        race_id: u8,
        sex: u8,
        seed: usize,
    ) -> Option<&str> {
        let bucket = self.name_gen.get(&(race_id, sex))?;
        if bucket.is_empty() {
            return None;
        }
        Some(bucket[seed % bucket.len()].as_str())
    }

    pub fn insert_barber_shop_cost_base_like_cpp(&mut self, level: u8, base_cost: f32) {
        self.barber_shop_cost_base.insert(level, base_cost);
    }

    pub fn insert_customization_option_cost_modifier_like_cpp(
        &mut self,
        option_id: i32,
        modifier: f32,
    ) {
        self.barber_option_cost_modifiers
            .insert(option_id, modifier);
    }

    /// C++ `Player::GetBarberShopCost` (`Player.cpp:25428-25451`).
    ///
    /// Computes copper cost over `gt/BarberShopCostBase.txt` (keyed by player level) and
    /// `ChrCustomizationOption.db2` `BarberShopCostModifier` for every customization choice
    /// whose `(option_id, choice_id)` is absent or differs from `current`.
    #[must_use]
    pub fn barber_shop_cost_like_cpp(
        &self,
        level: u8,
        current: &[(i32, i32)],
        requested: &[(i32, i32)],
    ) -> u64 {
        let Some(&base_cost) = self.barber_shop_cost_base.get(&level) else {
            return 0;
        };
        let mut cost: i64 = 0;
        for &(option_id, choice_id) in requested {
            let unchanged = current
                .iter()
                .any(|&(cur_opt, cur_choice)| cur_opt == option_id && cur_choice == choice_id);
            if !unchanged
                && let Some(&modifier) = self.barber_option_cost_modifiers.get(&option_id)
            {
                let delta = (base_cost * modifier) as i64;
                cost = cost.saturating_add(delta);
            }
        }
        cost.max(0) as u64
    }
}

db2_store!(NameGenStore, NameGenEntry);
db2_store!(PowerDisplayStore, PowerDisplayEntry);
db2_store!(PowerTypeStore, PowerTypeEntry);

impl BarberShopStyleStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "BarberShopStyle.db2", |id, idx, r| {
            BarberShopStyleEntry {
                id,
                display_name: r.get_field_string(idx, 0),
                description: r.get_field_string(idx, 1),
                style_type: r.get_field_u8(idx, 3),
                cost_modifier: f32_field(r, idx, 4),
                race: r.get_field_u8(idx, 5),
                sex: r.get_field_u8(idx, 6),
                data: r.get_field_u8(idx, 7),
            }
        })
    }
}

impl CharacterLoadoutStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "CharacterLoadout.db2", |id, idx, r| {
            CharacterLoadoutEntry {
                id,
                race_mask: r.get_field_i64(idx, 0),
                chr_class_id: r.get_field_i8(idx, 2),
                purpose: r.get_field_i32(idx, 3),
                item_context: r.get_field_i8(idx, 4),
            }
        })
    }
}

impl CharacterLoadoutItemStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "CharacterLoadoutItem.db2",
            |id, idx, r| CharacterLoadoutItemEntry {
                id,
                character_loadout_id: r.get_relationship_id(idx).unwrap_or(0),
                item_id: r.get_field_u32(idx, 1),
            },
        )
    }
}

impl CharacterLoadoutStore {
    /// C++ `ObjectMgr::LoadPlayerCreateInfo` new-character filter:
    /// `IsForNewCharacter()` (Purpose == 9, DB2Structure.h:568) + RaceMask
    /// (bit `1 << (race - 1)`) + ChrClassID.
    pub fn new_character_loadouts_for(&self, race: u8, class: u8) -> Vec<&CharacterLoadoutEntry> {
        let Some(race_bit) = race
            .checked_sub(1)
            .and_then(|shift| 1i64.checked_shl(u32::from(shift)))
        else {
            return Vec::new();
        };

        let mut loadouts: Vec<_> = self
            .entries
            .values()
            .filter(|entry| {
                entry.purpose == 9
                    && (entry.race_mask & race_bit) != 0
                    && entry.chr_class_id == class as i8
            })
            .collect();
        // `DB2Store.h::DB2Storage::begin` is ID-ordered; `ObjectMgr.cpp`
        // `LoadPlayerCreateInfo` consumes that order.
        loadouts.sort_unstable_by_key(|entry| entry.id);
        loadouts
    }
}

impl CharacterLoadoutItemStore {
    /// Item IDs of one loadout, in ascending DB2 row-ID order.
    pub fn items_for_loadout(&self, loadout_id: u32) -> Vec<u32> {
        let mut items: Vec<_> = self
            .entries
            .values()
            .filter(|entry| entry.character_loadout_id == loadout_id)
            .collect();
        // `DB2Store.h::DB2Storage::begin` is ID-ordered, as consumed by
        // `ObjectMgr.cpp` `LoadPlayerCreateInfo`.
        items.sort_unstable_by_key(|entry| entry.id);
        items.into_iter().map(|entry| entry.item_id).collect()
    }
}

impl ChrClassUiDisplayStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ChrClassUIDisplay.db2", |id, idx, r| {
            ChrClassUiDisplayEntry {
                id,
                chr_classes_id: r.get_field_u8(idx, 0),
                adv_guide_player_condition_id: r.get_field_u32(idx, 1),
                splash_player_condition_id: r.get_field_u32(idx, 2),
            }
        })
    }
}

impl ChrClassesStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ChrClasses.db2", |id, idx, r| {
            ChrClassesEntry {
                id,
                name: r.get_field_string(idx, 0),
                filename: r.get_field_string(idx, 1),
                name_male: r.get_field_string(idx, 2),
                name_female: r.get_field_string(idx, 3),
                pet_name_token: r.get_field_string(idx, 4),
                create_screen_file_data_id: r.get_field_u32(idx, 6),
                select_screen_file_data_id: r.get_field_u32(idx, 7),
                icon_file_data_id: r.get_field_u32(idx, 8),
                low_res_screen_file_data_id: r.get_field_u32(idx, 9),
                flags: r.get_field_i32(idx, 10),
                starting_level: r.get_field_i32(idx, 11),
                armor_type_mask: r.get_field_u32(idx, 12),
                cinematic_sequence_id: r.get_field_u16(idx, 13),
                default_spec: r.get_field_u16(idx, 14),
                has_strength_attack_bonus: r.get_field_u8(idx, 15),
                primary_stat_priority: r.get_field_u8(idx, 16),
                display_power: r.get_field_u8(idx, 17),
                ranged_attack_power_per_agility: r.get_field_u8(idx, 18),
                attack_power_per_agility: r.get_field_u8(idx, 19),
                attack_power_per_strength: r.get_field_u8(idx, 20),
                spell_class_set: r.get_field_u8(idx, 21),
                roles_mask: r.get_field_u8(idx, 22),
                damage_bonus_stat: r.get_field_u8(idx, 23),
                has_relic_slot: r.get_field_u8(idx, 24),
            }
        })
    }
}

impl ChrClassesXPowerTypesStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ChrClassesXPowerTypes.db2",
            |id, idx, r| ChrClassesXPowerTypesEntry {
                id,
                power_type: r.get_field_i8(idx, 0),
                class_id: r.get_relationship_id(idx).unwrap_or(0),
            },
        )
    }
}

impl ChrCustomizationChoiceStore {
    pub fn entries(&self) -> impl Iterator<Item = &ChrCustomizationChoiceEntry> {
        self.entries.values()
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ChrCustomizationChoice.db2",
            |id, idx, r| ChrCustomizationChoiceEntry {
                id,
                name: r.get_field_string(idx, 0),
                chr_customization_option_id: r.get_relationship_id(idx).unwrap_or(0),
                chr_customization_req_id: r.get_field_i32(idx, 3),
                chr_customization_vis_req_id: r.get_field_i32(idx, 4),
                sort_order: r.get_field_u16(idx, 5),
                ui_order_index: r.get_field_u16(idx, 6),
                flags: r.get_field_i32(idx, 7),
                added_in_patch: r.get_field_i32(idx, 8),
                sound_kit_id: r.get_field_i32(idx, 9),
                swatch_color: std::array::from_fn(|i| r.get_array_element(idx, 10, i, 32) as i32),
            },
        )
    }
}

impl ChrCustomizationDisplayInfoStore {
    pub fn entries(&self) -> impl Iterator<Item = &ChrCustomizationDisplayInfoEntry> {
        self.entries.values()
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ChrCustomizationDisplayInfo.db2",
            |id, idx, r| ChrCustomizationDisplayInfoEntry {
                id,
                shapeshift_form_id: r.get_field_i32(idx, 1),
                display_id: r.get_field_i32(idx, 2),
                barber_shop_min_camera_distance: f32_field(r, idx, 3),
                barber_shop_height_offset: f32_field(r, idx, 4),
            },
        )
    }
}
