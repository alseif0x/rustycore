// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! DB2 file loaders for character customization, race, name-gen, and power stores.

use super::*;

impl ChrCustomizationElementStore {
    pub fn entries(&self) -> impl Iterator<Item = &ChrCustomizationElementEntry> {
        self.entries.values()
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ChrCustomizationElement.db2",
            |id, idx, r| ChrCustomizationElementEntry {
                id,
                chr_customization_choice_id: r.get_field_i32(idx, 1),
                related_chr_customization_choice_id: r.get_field_i32(idx, 2),
                chr_customization_geoset_id: r.get_field_i32(idx, 3),
                chr_customization_skinned_model_id: r.get_field_i32(idx, 4),
                chr_customization_material_id: r.get_field_i32(idx, 5),
                chr_customization_bone_set_id: r.get_field_i32(idx, 6),
                chr_customization_cond_model_id: r.get_field_i32(idx, 7),
                chr_customization_display_info_id: r.get_field_i32(idx, 8),
                chr_cust_item_geo_modify_id: r.get_field_i32(idx, 9),
                chr_customization_voice_id: r.get_field_i32(idx, 10),
                anim_kit_id: r.get_field_i32(idx, 11),
                particle_color_id: r.get_field_i32(idx, 12),
            },
        )
    }
}

impl ChrCustomizationOptionStore {
    pub fn entries(&self) -> impl Iterator<Item = &ChrCustomizationOptionEntry> {
        self.entries.values()
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ChrCustomizationOption.db2",
            |id, idx, r| ChrCustomizationOptionEntry {
                id,
                name: r.get_field_string(idx, 0),
                secondary_id: r.get_field_u16(idx, 2),
                flags: r.get_field_i32(idx, 3),
                chr_model_id: r.get_relationship_id(idx).unwrap_or(0),
                sort_index: r.get_field_i32(idx, 5),
                chr_customization_category_id: r.get_field_i32(idx, 6),
                option_type: r.get_field_i32(idx, 7),
                barber_shop_cost_modifier: f32_field(r, idx, 8),
                chr_customization_id: r.get_field_i32(idx, 9),
                chr_customization_req_id: r.get_field_i32(idx, 10),
                ui_order_index: r.get_field_i32(idx, 11),
            },
        )
    }
}

impl ChrCustomizationReqStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ChrCustomizationReq.db2", |id, idx, r| {
            ChrCustomizationReqEntry {
                id,
                race_mask: r.get_field_i64(idx, 0),
                req_source: r.get_field_string(idx, 1),
                flags: r.get_field_i32(idx, 3),
                class_mask: r.get_field_i32(idx, 4),
                achievement_id: r.get_field_i32(idx, 5),
                quest_id: r.get_field_i32(idx, 6),
                override_archive: r.get_field_i32(idx, 7),
                item_modified_appearance_id: r.get_field_i32(idx, 8),
            }
        })
    }
}

impl ChrCustomizationReqChoiceStore {
    pub fn entries(&self) -> impl Iterator<Item = &ChrCustomizationReqChoiceEntry> {
        self.entries.values()
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ChrCustomizationReqChoice.db2",
            |id, idx, r| ChrCustomizationReqChoiceEntry {
                id,
                chr_customization_choice_id: r.get_field_i32(idx, 0),
                chr_customization_req_id: r.get_relationship_id(idx).unwrap_or(0),
            },
        )
    }
}

impl ChrModelStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ChrModel.db2", |id, idx, r| {
            ChrModelEntry {
                id,
                face_customization_offset: f32_array::<3>(r, idx, 0),
                customize_offset: f32_array::<3>(r, idx, 1),
                sex: r.get_field_i8(idx, 3),
                display_id: r.get_field_i32(idx, 4),
                char_component_texture_layout_id: r.get_field_i32(idx, 5),
                flags: r.get_field_i32(idx, 6),
                skeleton_file_data_id: r.get_field_i32(idx, 7),
                model_fallback_chr_model_id: r.get_relationship_id(idx).unwrap_or(0) as i32,
                texture_fallback_chr_model_id: r.get_field_i32(idx, 9),
                helm_vis_fallback_chr_model_id: r.get_field_i32(idx, 10),
                customize_scale: f32_field(r, idx, 11),
                customize_facing: f32_field(r, idx, 12),
                camera_distance_offset: f32_field(r, idx, 13),
                barber_shop_camera_offset_scale: f32_field(r, idx, 14),
                barber_shop_camera_height_offset_scale: f32_field(r, idx, 15),
                barber_shop_camera_rotation_offset: f32_field(r, idx, 16),
            }
        })
    }
}

impl ChrRaceXChrModelStore {
    pub fn entries(&self) -> impl Iterator<Item = &ChrRaceXChrModelEntry> {
        self.entries.values()
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ChrRaceXChrModel.db2", |id, idx, r| {
            ChrRaceXChrModelEntry {
                id,
                chr_races_id: r.get_relationship_id(idx).unwrap_or(0),
                chr_model_id: r.get_field_i32(idx, 1),
                sex: r.get_field_i32(idx, 2),
                allowed_transmog_slots: r.get_field_i32(idx, 3),
            }
        })
    }
}

impl ChrRacesStore {
    /// Whether any configured race selects this nonzero resurrection-sickness spell.
    pub fn is_resurrection_sickness_spell(&self, spell_id: i32) -> bool {
        spell_id != 0
            && self
                .entries
                .values()
                .any(|race| race.res_sickness_spell_id == spell_id)
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        let mut store: Self = load_store(data_dir, locale, "ChrRaces.db2", |id, idx, r| {
            ChrRacesEntry {
                id,
                client_prefix: r.get_field_string(idx, 0),
                client_file_string: r.get_field_string(idx, 1),
                name: r.get_field_string(idx, 2),
                flags: r.get_field_i32(idx, 15),
                male_display_id: r.get_field_u32(idx, 16),
                female_display_id: r.get_field_u32(idx, 17),
                high_res_male_display_id: r.get_field_u32(idx, 18),
                high_res_female_display_id: r.get_field_u32(idx, 19),
                res_sickness_spell_id: r.get_field_i32(idx, 20),
                splash_sound_id: r.get_field_i32(idx, 21),
                create_screen_file_data_id: r.get_field_i32(idx, 22),
                select_screen_file_data_id: r.get_field_i32(idx, 23),
                low_res_screen_file_data_id: r.get_field_i32(idx, 24),
                altered_form_start_visual_kit_id: std::array::from_fn(|i| {
                    r.get_array_element(idx, 25, i, 32)
                }),
                altered_form_finish_visual_kit_id: std::array::from_fn(|i| {
                    r.get_array_element(idx, 26, i, 32)
                }),
                heritage_armor_achievement_id: r.get_field_i32(idx, 27),
                starting_level: r.get_field_i32(idx, 28),
                ui_display_order: r.get_field_i32(idx, 29),
                playable_race_bit: r.get_field_i32(idx, 30),
                female_skeleton_file_data_id: r.get_field_i32(idx, 31),
                male_skeleton_file_data_id: r.get_field_i32(idx, 32),
                helmet_anim_scaling_race_id: r.get_field_i32(idx, 33),
                transmogrify_disabled_slot_mask: r.get_field_i32(idx, 34),
                faction_id: r.get_field_i16(idx, 39),
                cinematic_sequence_id: r.get_field_i16(idx, 40),
                base_language: r.get_field_i8(idx, 41),
                creature_type: r.get_field_i8(idx, 42),
                alliance: r.get_field_i8(idx, 43),
                race_related: r.get_field_i8(idx, 44),
                unaltered_visual_race_id: r.get_field_i8(idx, 45),
                default_class_id: r.get_field_i8(idx, 46),
                neutral_race_id: r.get_field_i8(idx, 47),
            }
        })?;
        if let Ok(name_gen) = NameGenStore::load(data_dir, locale) {
            for entry in name_gen.entries.values() {
                if !entry.name.is_empty() {
                    store.insert_name_gen_entry_like_cpp(
                        entry.race_id,
                        entry.sex,
                        entry.name.clone(),
                    );
                }
            }
        }
        if let Ok(options) = ChrCustomizationOptionStore::load(data_dir, locale) {
            for entry in options.entries.values() {
                if let Ok(option_id) = i32::try_from(entry.id) {
                    store.insert_customization_option_cost_modifier_like_cpp(
                        option_id,
                        entry.barber_shop_cost_modifier,
                    );
                }
            }
        }
        let gt_path = Path::new(data_dir)
            .join("gt")
            .join("BarberShopCostBase.txt");
        if let Ok(contents) = std::fs::read_to_string(&gt_path) {
            for line in contents.lines().skip(1) {
                let mut cols = line.split_whitespace();
                if let (Some(level_str), Some(cost_str)) = (cols.next(), cols.next())
                    && let (Ok(level), Ok(cost)) =
                        (level_str.parse::<u8>(), cost_str.parse::<f32>())
                {
                    store.insert_barber_shop_cost_base_like_cpp(level, cost);
                }
            }
        }
        Ok(store)
    }
}

impl NameGenStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "NameGen.db2", |id, idx, r| NameGenEntry {
            id,
            name: r.get_field_string(idx, 0),
            race_id: r.get_field_u8(idx, 1),
            sex: r.get_field_u8(idx, 2),
        })
    }

    /// C++ `DB2Manager::GetNameGenEntry(uint8 race, uint8 gender)` (`DB2Stores.cpp:2409-2420`).
    #[must_use]
    pub fn random_name_for_race_sex_like_cpp(
        &self,
        race_id: u8,
        sex: u8,
        seed: usize,
    ) -> Option<&str> {
        let mut matches: Vec<&str> = self
            .entries
            .values()
            .filter(|e| e.race_id == race_id && e.sex == sex && !e.name.is_empty())
            .map(|e| e.name.as_str())
            .collect();
        if matches.is_empty() {
            return None;
        }
        matches.sort_unstable();
        Some(matches[seed % matches.len()])
    }
}

impl CharTitlesStore {
    /// Load C++ `sCharTitlesStore` (`CharTitles.db2`, `DB2Structure.h:551-558`,
    /// `DB2Metadata.h:1707-1718`: `Name`, `Name1`, `MaskID`, `Flags`).
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "CharTitles.db2", |id, idx, r| {
            CharTitlesEntry {
                id,
                name: r.get_field_string(idx, 0),
                name1: r.get_field_string(idx, 1),
                mask_id: r.get_field_i16(idx, 2),
                flags: r.get_field_i8(idx, 3),
            }
        })
    }

    /// Resolve a `CharTitles.db2` row `ID` to its non-negative `MaskID` bit
    /// index used by C++ `Player::SetTitle` (`Player.cpp:25512-25535`).
    pub fn mask_id_for_title_like_cpp(&self, title_id: u32) -> Option<u32> {
        let entry = self.entries.get(&title_id)?;
        u32::try_from(entry.mask_id).ok()
    }
}

impl PowerDisplayStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PowerDisplay.db2", |id, idx, r| {
            PowerDisplayEntry {
                id,
                global_string_base_tag: r.get_field_string(idx, 0),
                actual_type: r.get_field_u8(idx, 1),
                red: r.get_field_u8(idx, 2),
                green: r.get_field_u8(idx, 3),
                blue: r.get_field_u8(idx, 4),
            }
        })
    }
}

impl PowerTypeStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "PowerType.db2", |id, idx, r| {
            PowerTypeEntry {
                id,
                name_global_string_tag: r.get_field_string(idx, 0),
                cost_global_string_tag: r.get_field_string(idx, 1),
                power_type_enum: r.get_field_i8(idx, 2),
                min_power: r.get_field_i32(idx, 3),
                max_base_power: r.get_field_i32(idx, 4),
                center_power: r.get_field_i32(idx, 5),
                default_power: r.get_field_i32(idx, 6),
                display_modifier: r.get_field_i32(idx, 7),
                regen_interrupt_time_ms: r.get_field_i32(idx, 8),
                regen_peace: f32_field(r, idx, 9),
                regen_combat: f32_field(r, idx, 10),
                flags: r.get_field_i16(idx, 11),
            }
        })
    }

    /// Apply C++ `DB2StorageBase::LoadFromDB` ordering for `PowerType.db2`:
    /// official rows first, then custom rows. A SQL row replaces the client
    /// record with the same DB2 ID before enum-keyed runtime lookup.
    pub fn apply_hotfix_overlays_like_cpp(
        &mut self,
        official: impl IntoIterator<Item = PowerTypeEntry>,
        custom: impl IntoIterator<Item = PowerTypeEntry>,
    ) -> usize {
        let mut count = 0usize;
        for entry in official.into_iter().chain(custom) {
            self.overlay_hotfix_row_like_cpp(entry);
            count += 1;
        }
        count
    }

    fn overlay_hotfix_row_like_cpp(&mut self, entry: PowerTypeEntry) {
        self.entries.insert(entry.id, entry);
    }

    /// C++ `DB2Manager::GetPowerTypeEntry(Powers)` indexes by
    /// `PowerTypeEntry::PowerTypeEnum`, not by the DB2 row ID.
    pub fn get_by_power_type_like_cpp(&self, power_type: i8) -> Option<&PowerTypeEntry> {
        self.entries
            .values()
            .find(|entry| entry.power_type_enum == power_type)
    }

    /// C++ `PowerTypeEntry::GetFlags().HasFlag(PowerTypeFlags::UseRegenInterrupt)`
    /// (`DBCEnums.h:1799`), read by `Player::RegeneratePower`
    /// (`Player.cpp:1706`) and `Unit::EnergizeBySpell` (`Unit.cpp:6583`).
    /// A missing entry is false, matching C++'s early return when
    /// `GetPowerTypeEntry` yields nothing.
    pub fn uses_regen_interrupt_like_cpp(&self, power_type: i8) -> bool {
        self.get_by_power_type_like_cpp(power_type)
            .is_some_and(|entry| entry.flags & POWER_TYPE_FLAG_USE_REGEN_INTERRUPT_LIKE_CPP != 0)
    }

    /// Mirrors the creature-specific create/max/current power rules in:
    /// - `Creature::UpdateLevelDependantStats`
    /// - `Creature::GetCreatePowerValue`
    /// - `Unit::GetCreatePowerValue`
    /// - `Unit::UpdateMaxPower`
    pub fn creature_initial_power_like_cpp(
        &self,
        power_type: i8,
        create_mana: i32,
        mana_modifier: f32,
    ) -> CreatureInitialPowerLikeCpp {
        const UNITS_USE_DEFAULT_POWER_ON_INIT: u16 = 0x0020;
        const IS_USED_BY_NPCS: u16 = 0x0080;

        let entry = self.get_by_power_type_like_cpp(power_type);
        let create_power = match entry {
            Some(entry) if (entry.flags as u16 & IS_USED_BY_NPCS) == 0 => 0,
            _ if power_type == 0 => create_mana.max(0),
            Some(entry) => entry.max_base_power,
            None => 0,
        };
        let max_power = ((create_power as f32) * mana_modifier)
            .round()
            .clamp(0.0, i32::MAX as f32) as i32;
        let power = entry.map_or(0, |entry| {
            if entry.flags as u16 & UNITS_USE_DEFAULT_POWER_ON_INIT != 0 {
                entry.default_power.min(max_power)
            } else {
                max_power
            }
        });

        CreatureInitialPowerLikeCpp { max_power, power }
    }
}

pub(super) fn load_store<T, S>(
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

pub(super) fn f32_field(reader: &Wdc4Reader, record_idx: usize, field: usize) -> f32 {
    f32::from_bits(reader.get_field_u32(record_idx, field))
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

impl_from_entries!(BarberShopStyleStore, BarberShopStyleEntry);
impl_from_entries!(CharTitlesStore, CharTitlesEntry);
impl_from_entries!(CharacterLoadoutStore, CharacterLoadoutEntry);
impl_from_entries!(CharacterLoadoutItemStore, CharacterLoadoutItemEntry);
impl_from_entries!(ChrClassUiDisplayStore, ChrClassUiDisplayEntry);
impl_from_entries!(ChrClassesStore, ChrClassesEntry);
impl_from_entries!(ChrClassesXPowerTypesStore, ChrClassesXPowerTypesEntry);
impl_from_entries!(ChrCustomizationChoiceStore, ChrCustomizationChoiceEntry);
impl_from_entries!(
    ChrCustomizationDisplayInfoStore,
    ChrCustomizationDisplayInfoEntry
);
impl_from_entries!(ChrCustomizationElementStore, ChrCustomizationElementEntry);
impl_from_entries!(ChrCustomizationOptionStore, ChrCustomizationOptionEntry);
impl_from_entries!(ChrCustomizationReqStore, ChrCustomizationReqEntry);
impl_from_entries!(
    ChrCustomizationReqChoiceStore,
    ChrCustomizationReqChoiceEntry
);
impl_from_entries!(ChrModelStore, ChrModelEntry);
impl_from_entries!(ChrRaceXChrModelStore, ChrRaceXChrModelEntry);
impl_from_entries!(ChrRacesStore, ChrRacesEntry);
impl_from_entries!(NameGenStore, NameGenEntry);
impl_from_entries!(PowerDisplayStore, PowerDisplayEntry);
impl_from_entries!(PowerTypeStore, PowerTypeEntry);

#[cfg(test)]
mod tests {
    use super::*;

    fn power_type_entry(
        id: u32,
        power_type_enum: i8,
        max_base_power: i32,
        default_power: i32,
        flags: i16,
    ) -> PowerTypeEntry {
        PowerTypeEntry {
            id,
            name_global_string_tag: String::new(),
            cost_global_string_tag: String::new(),
            power_type_enum,
            min_power: 0,
            max_base_power,
            center_power: 0,
            default_power,
            display_modifier: 1,
            regen_interrupt_time_ms: 0,
            regen_peace: 0.0,
            regen_combat: 0.0,
            flags,
        }
    }

    #[test]
    fn character_loadout_item_uses_cpp_parent_relationship() {
        let store = CharacterLoadoutItemStore::from_entries([CharacterLoadoutItemEntry {
            id: 1,
            character_loadout_id: 9,
            item_id: 6948,
        }]);

        assert_eq!(store.get(1).unwrap().character_loadout_id, 9);
    }

    #[test]
    fn creature_initial_power_keys_by_enum_and_honors_cpp_flags() {
        let store = PowerTypeStore::from_entries([
            power_type_entry(700, 2, 100, 25, 0x0080),
            power_type_entry(701, 3, 120, 40, 0x0020 | 0x0080),
            power_type_entry(702, 6, 1_000, 0, 0),
        ]);

        assert_eq!(
            store.creature_initial_power_like_cpp(2, 999, 1.5),
            CreatureInitialPowerLikeCpp {
                max_power: 150,
                power: 150,
            },
            "C++ keys PowerType by enum and fills NPC powers without the default flag"
        );
        assert_eq!(
            store.creature_initial_power_like_cpp(3, 999, 2.0),
            CreatureInitialPowerLikeCpp {
                max_power: 240,
                power: 40,
            },
            "UnitsUseDefaultPowerOnInit preserves the DB2 DefaultPower"
        );
        assert_eq!(
            store.creature_initial_power_like_cpp(6, 999, 1.0),
            CreatureInitialPowerLikeCpp {
                max_power: 0,
                power: 0,
            },
            "Creature::GetCreatePowerValue rejects powers without IsUsedByNPCs"
        );
    }

    #[test]
    fn use_regen_interrupt_reads_the_db2_flag_like_cpp() {
        let store = PowerTypeStore::from_entries([
            power_type_entry(700, 0, 0, 0, 0x0002),
            power_type_entry(701, 3, 0, 0, 0),
        ]);

        assert!(
            store.uses_regen_interrupt_like_cpp(0),
            "C++ `PowerTypeFlags::UseRegenInterrupt` is 0x0002"
        );
        assert!(!store.uses_regen_interrupt_like_cpp(3));
        assert!(
            !store.uses_regen_interrupt_like_cpp(9),
            "a missing PowerType entry is false, like C++'s null GetPowerTypeEntry"
        );
    }

    #[test]
    fn power_type_hotfix_row_replaces_db2_record_before_enum_lookup() {
        let mut store = PowerTypeStore::from_entries([power_type_entry(700, 2, 100, 25, 0x0080)]);

        store.overlay_hotfix_row_like_cpp(power_type_entry(700, 2, 175, 40, 0x0020 | 0x0080));

        assert_eq!(
            store.creature_initial_power_like_cpp(2, 999, 2.0),
            CreatureInitialPowerLikeCpp {
                max_power: 350,
                power: 40,
            },
            "C++ hotfix overlays replace the DB2 row by ID before PowerTypeEnum lookup"
        );
    }

    #[test]
    fn creature_initial_mana_uses_create_mana_and_cpp_rounding() {
        let store = PowerTypeStore::from_entries([power_type_entry(900, 0, 9_999, 0, 0x0080)]);

        assert_eq!(
            store.creature_initial_power_like_cpp(0, 101, 1.5),
            CreatureInitialPowerLikeCpp {
                max_power: 152,
                power: 152,
            },
            "Unit::GetCreatePowerValue uses BaseMana for POWER_MANA and UpdateMaxPower lroundf"
        );
    }

    #[test]
    fn load_character_progression_db2_subbatch_when_fixtures_exist() {
        let data_dir = "/home/server/woltk-server-core/Data";
        let locale = "esES";
        let dbc_dir = Path::new(data_dir).join("dbc").join(locale);
        if !dbc_dir.exists() {
            eprintln!(
                "Skipping test: DB2 fixture directory not found at {}",
                dbc_dir.display()
            );
            return;
        }

        macro_rules! load_if_exists {
            ($file:literal, $store:ty) => {
                if dbc_dir.join($file).exists() {
                    let _store = <$store>::load(data_dir, locale)
                        .unwrap_or_else(|error| panic!("failed to load {}: {error:#}", $file));
                }
            };
        }

        load_if_exists!("BarberShopStyle.db2", BarberShopStyleStore);
        load_if_exists!("CharTitles.db2", CharTitlesStore);
        load_if_exists!("CharacterLoadout.db2", CharacterLoadoutStore);
        load_if_exists!("CharacterLoadoutItem.db2", CharacterLoadoutItemStore);
        load_if_exists!("ChrClassUIDisplay.db2", ChrClassUiDisplayStore);
        load_if_exists!("ChrClasses.db2", ChrClassesStore);
        load_if_exists!("ChrClassesXPowerTypes.db2", ChrClassesXPowerTypesStore);
        load_if_exists!("ChrCustomizationChoice.db2", ChrCustomizationChoiceStore);
        load_if_exists!(
            "ChrCustomizationDisplayInfo.db2",
            ChrCustomizationDisplayInfoStore
        );
        load_if_exists!("ChrCustomizationElement.db2", ChrCustomizationElementStore);
        load_if_exists!("ChrCustomizationOption.db2", ChrCustomizationOptionStore);
        load_if_exists!("ChrCustomizationReq.db2", ChrCustomizationReqStore);
        load_if_exists!(
            "ChrCustomizationReqChoice.db2",
            ChrCustomizationReqChoiceStore
        );
        load_if_exists!("ChrModel.db2", ChrModelStore);
        load_if_exists!("ChrRaceXChrModel.db2", ChrRaceXChrModelStore);
        load_if_exists!("ChrRaces.db2", ChrRacesStore);
        load_if_exists!("NameGen.db2", NameGenStore);
        load_if_exists!("PowerDisplay.db2", PowerDisplayStore);
        load_if_exists!("PowerType.db2", PowerTypeStore);
    }

    #[test]
    fn char_titles_store_resolves_mask_id_and_rejects_negative_or_missing_like_cpp() {
        let store = CharTitlesStore::from_entries([
            CharTitlesEntry {
                id: 1,
                name: "Private %s".into(),
                name1: "Private %s".into(),
                mask_id: 0,
                flags: 0,
            },
            CharTitlesEntry {
                id: 77,
                name: "Champion of the Frozen Wastes %s".into(),
                name1: "Champion of the Frozen Wastes %s".into(),
                mask_id: 42,
                flags: 0,
            },
            CharTitlesEntry {
                id: 99,
                name: "Unindexed %s".into(),
                name1: "Unindexed %s".into(),
                mask_id: -1,
                flags: 0,
            },
        ]);
        assert_eq!(store.mask_id_for_title_like_cpp(1), Some(0));
        assert_eq!(store.mask_id_for_title_like_cpp(77), Some(42));
        assert_eq!(store.mask_id_for_title_like_cpp(99), None);
        assert_eq!(store.mask_id_for_title_like_cpp(1234), None);

        // If the real 3.4.3 CharTitles.db2 is present on disk, verify field offsets
        // against ID 1 ("Private %s", MaskID 1) and confirm real rows where MaskID != ID.
        let data_dir = "/home/server/woltk-server-core/Data";
        if std::path::Path::new(&format!("{data_dir}/dbc/enUS/CharTitles.db2")).exists() {
            let live = CharTitlesStore::load(data_dir, "enUS").expect("CharTitles.db2 loads");
            assert!(!live.is_empty());
            let private = live.get(1).expect("CharTitles ID 1 (Private)");
            assert!(
                private.name.contains("Private"),
                "expected Private title name, got {:?}",
                private.name
            );
            assert_eq!(private.mask_id, 1);
            assert_eq!(live.mask_id_for_title_like_cpp(1), Some(1));
            assert!(
                live.entries
                    .values()
                    .any(|entry| entry.mask_id >= 0 && u32::from(entry.mask_id as u16) != entry.id),
                "real 3.4.3 CharTitles.db2 must have rows whose MaskID differs from row ID"
            );
        }
    }
}
