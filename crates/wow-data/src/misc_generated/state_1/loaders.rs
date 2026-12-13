// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! DB2 file loaders for miscellaneous generated stores (part 1).

use super::*;

impl AdventureJournalStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "AdventureJournal.db2", |id, idx, r| {
            AdventureJournalEntry {
                id,
                name: r.get_field_string(idx, 0),
                description: r.get_field_string(idx, 1),
                button_text: r.get_field_string(idx, 2),
                reward_description: r.get_field_string(idx, 3),
                continue_description: r.get_field_string(idx, 4),
                journal_type: r.get_field_u8(idx, 5),
                player_condition_id: r.get_field_u32(idx, 6),
                flags: r.get_field_i32(idx, 7),
                button_action_type: r.get_field_u8(idx, 8),
                texture_file_data_id: r.get_field_i32(idx, 9),
                lfg_dungeon_id: r.get_field_u16(idx, 10),
                quest_id: r.get_field_u32(idx, 11),
                battle_master_list_id: r.get_field_u16(idx, 12),
                priority_min: r.get_field_u8(idx, 13),
                priority_max: r.get_field_u8(idx, 14),
                item_id: r.get_field_i32(idx, 15),
                item_quantity: r.get_field_u32(idx, 16),
                currency_type: r.get_field_u16(idx, 17),
                currency_quantity: r.get_field_u8(idx, 18),
                ui_map_id: r.get_field_u16(idx, 19),
                bonus_player_condition_id: std::array::from_fn(|i| {
                    r.get_array_element(idx, 20, i, 32)
                }),
                bonus_value: std::array::from_fn(|i| r.get_array_element(idx, 21, i, 8) as u8),
            }
        })
    }
}

impl AdventureMapPoiStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "AdventureMapPOI.db2", |id, idx, r| {
            AdventureMapPoiEntry {
                id,
                title: r.get_field_string(idx, 0),
                description: r.get_field_string(idx, 1),
                world_position: f32_array::<2>(r, idx, 2),
                poi_type: r.get_field_i8(idx, 3),
                player_condition_id: r.get_field_u32(idx, 4),
                quest_id: r.get_field_u32(idx, 5),
                lfg_dungeon_id: r.get_field_u32(idx, 6),
                reward_item_id: r.get_field_i32(idx, 7),
                ui_texture_atlas_member_id: r.get_field_u32(idx, 8),
                ui_texture_kit_id: r.get_field_u32(idx, 9),
                map_id: r.get_field_i32(idx, 10),
                area_table_id: r.get_field_u32(idx, 11),
            }
        })
    }

    /// C++ `sAdventureMapPOIStore` scan used by `HandleAdventureMapStartQuest`.
    pub fn find_start_quest_poi_like_cpp(
        &self,
        quest_id: u32,
        mut meets_player_condition: impl FnMut(u32) -> bool,
    ) -> Option<&AdventureMapPoiEntry> {
        let mut entries: Vec<_> = self.entries.values().collect();
        entries.sort_by_key(|entry| entry.id);
        entries.into_iter().find(|entry| {
            entry.quest_id == quest_id && meets_player_condition(entry.player_condition_id)
        })
    }
}

impl BannedAddonsStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "BannedAddons.db2", |id, idx, r| {
            BannedAddonsEntry {
                id,
                name: r.get_field_string(idx, 0),
                version: r.get_field_string(idx, 1),
                flags: r.get_field_u8(idx, 2),
            }
        })
    }
}

impl BroadcastTextStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "BroadcastText.db2", |id, idx, r| {
            BroadcastTextEntry {
                id,
                text: r.get_field_string(idx, 0),
                text1: r.get_field_string(idx, 1),
                language_id: r.get_field_i32(idx, 3),
                condition_id: r.get_field_i32(idx, 4),
                emotes_id: r.get_field_u16(idx, 5),
                flags: r.get_field_u8(idx, 6),
                chat_bubble_duration_ms: r.get_field_u32(idx, 7),
                voice_over_priority_id: r.get_field_i32(idx, 8),
                sound_kit_id: std::array::from_fn(|i| r.get_array_element(idx, 9, i, 32)),
                emote_id: std::array::from_fn(|i| r.get_array_element(idx, 10, i, 16) as u16),
                emote_delay: std::array::from_fn(|i| r.get_array_element(idx, 11, i, 16) as u16),
            }
        })
    }
}

impl CfgCategoriesStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "Cfg_Categories.db2", |id, idx, r| {
            CfgCategoriesEntry {
                id,
                name: r.get_field_string(idx, 0),
                locale_mask: r.get_field_u16(idx, 1),
                create_charset_mask: r.get_field_u8(idx, 2),
                existing_charset_mask: r.get_field_u8(idx, 3),
                flags: r.get_field_u8(idx, 4),
                order: r.get_field_i8(idx, 5),
            }
        })
    }
}

impl CfgRegionsStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "Cfg_Regions.db2", |id, idx, r| {
            CfgRegionsEntry {
                id,
                tag: r.get_field_string(idx, 0),
                region_id: r.get_field_u16(idx, 1),
                raid_origin: r.get_field_u32(idx, 2),
                region_group_mask: r.get_field_u8(idx, 3),
                challenge_origin: r.get_field_u32(idx, 4),
            }
        })
    }
}

impl ChatChannelsStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ChatChannels.db2", |id, idx, r| {
            ChatChannelsEntry {
                id,
                name: r.get_field_string(idx, 0),
                shortcut: r.get_field_string(idx, 1),
                flags: r.get_field_i32(idx, 3),
                faction_group: r.get_field_i8(idx, 4),
                ruleset: r.get_field_i32(idx, 5),
            }
        })
    }
}

impl CinematicCameraStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "CinematicCamera.db2", |id, idx, r| {
            CinematicCameraEntry {
                id,
                origin: f32_array::<3>(r, idx, 0),
                sound_id: r.get_field_u32(idx, 1),
                origin_facing: f32_field(r, idx, 2),
                file_data_id: r.get_field_u32(idx, 3),
            }
        })
    }
}

impl CinematicSequencesStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "CinematicSequences.db2", |id, idx, r| {
            CinematicSequencesEntry {
                id,
                sound_id: r.get_field_u32(idx, 0),
                camera: std::array::from_fn(|i| r.get_array_element(idx, 1, i, 16) as u16),
            }
        })
    }
}

impl ConditionalChrModelStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ConditionalChrModel.db2", |id, idx, r| {
            ConditionalChrModelEntry {
                id,
                db2_id: r.get_field_i32(idx, 0),
                chr_model_id: id,
                chr_customization_req_id: r.get_field_i32(idx, 2),
                player_condition_id: r.get_field_i32(idx, 3),
                flags: r.get_field_i32(idx, 4),
                chr_customization_category_id: r.get_field_i32(idx, 5),
            }
        })
    }
}

impl ConditionalContentTuningStore {
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(
            data_dir,
            locale,
            "ConditionalContentTuning.db2",
            |id, idx, r| ConditionalContentTuningEntry {
                id,
                order_index: r.get_field_i32(idx, 0),
                redirect_content_tuning_id: r.get_field_i32(idx, 1),
                redirect_flag: r.get_field_i32(idx, 2),
                parent_content_tuning_id: r.get_relationship_id(idx).unwrap_or(0),
            },
        )
    }
}

impl ExpectedStatStore {
    /// C++ `DB2Manager::EvaluateExpectedStat(ExpectedStatType::ArmorConstant,
    /// level, expansion, 0, CLASS_NONE)` (`DB2Stores.cpp:2103-2173`): the
    /// `(lvl, expansion_id)` row, falling back to `(lvl, -2)`, then `1.0f` when
    /// the level row is absent. `CLASS_NONE` applies no class modifier and
    /// `contentTuningId` is unused in the target build, so neither participates.
    pub fn armor_constant_like_cpp(&self, level: u32, expansion: i32) -> f32 {
        self.entries()
            .find(|entry| entry.lvl == level && entry.expansion_id == expansion)
            .or_else(|| {
                self.entries()
                    .find(|entry| entry.lvl == level && entry.expansion_id == -2)
            })
            .map_or(1.0, |entry| entry.armor_constant)
    }

    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        load_store(data_dir, locale, "ExpectedStat.db2", |id, idx, r| {
            ExpectedStatEntry {
                id,
                expansion_id: r.get_field_i32(idx, 0),
                creature_health: f32_field(r, idx, 1),
                player_health: f32_field(r, idx, 2),
                creature_auto_attack_dps: f32_field(r, idx, 3),
                creature_armor: f32_field(r, idx, 4),
                player_mana: f32_field(r, idx, 5),
                player_primary_stat: f32_field(r, idx, 6),
                player_secondary_stat: f32_field(r, idx, 7),
                armor_constant: f32_field(r, idx, 8),
                creature_spell_damage: f32_field(r, idx, 9),
                lvl: r.get_relationship_id(idx).unwrap_or(0),
            }
        })
    }
}
