// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character-creation defaults and restored-stat support.
//!
//! Session-independent: moved out of `wow-world` under #1263 F5.

use wow_constants::PowerType;
pub use wow_world_core::session::default_display_id;
use wow_world_core::session::primary_power_type_for_player_class_like_cpp as primary_power_type_for_class_like_cpp;

/// C++ `CLASS_DEATH_KNIGHT` (`SharedDefines.h`).
pub const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;
/// C++ `CONFIG_START_PLAYER_LEVEL` default (`World.cpp`).
pub const DEFAULT_START_PLAYER_LEVEL_LIKE_CPP: u8 = 1;
/// C++ `CONFIG_START_DEATH_KNIGHT_PLAYER_LEVEL` (`StartHeroicPlayerLevel`) default (`World.cpp`).
pub const DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP: u8 = 55;
/// Acherus: The Ebon Hold map ID (`playercreateinfo`, WotLK 3.4.3).
pub const ACHERUS_MAP_ID_LIKE_CPP: i32 = 609;
/// Plaguelands: The Scarlet Enclave zone ID (`playercreateinfo`, WotLK 3.4.3).
pub const ACHERUS_ZONE_ID_LIKE_CPP: i32 = 4298;
/// Hearthstone item ID (`CharStartOutfit.db2` / `CharacterLoadoutItem.db2`).
pub const HEARTHSTONE_ITEM_ID_LIKE_CPP: u32 = 6948;

/// C++ `Player::GetStartLevel` (`Player.cpp:22993-23027`): Death Knights spawn
/// at `StartHeroicPlayerLevel` (default 55), all other WotLK classes at 1.
pub const fn start_level_for_class_like_cpp(class: u8) -> u8 {
    if class == CLASS_DEATH_KNIGHT_LIKE_CPP {
        DEFAULT_START_HEROIC_PLAYER_LEVEL_LIKE_CPP
    } else {
        DEFAULT_START_PLAYER_LEVEL_LIKE_CPP
    }
}

/// Canonical WotLK 3.4.3 `playercreateinfo` `(race, class)` allowlist
/// (`Player::Create`, `Player.cpp:395-401`).
pub const fn is_valid_race_class_combination_like_cpp(race: u8, class: u8) -> bool {
    matches!(
        (race, class),
        // Human: Warrior, Paladin, Rogue, Priest, Death Knight, Mage, Warlock
        (1, 1 | 2 | 4 | 5 | 6 | 8 | 9)
            // Orc: Warrior, Hunter, Rogue, Death Knight, Shaman, Warlock
            | (2, 1 | 3 | 4 | 6 | 7 | 9)
            // Dwarf: Warrior, Paladin, Hunter, Rogue, Priest, Death Knight
            | (3, 1 | 2 | 3 | 4 | 5 | 6)
            // Night Elf: Warrior, Hunter, Rogue, Priest, Death Knight, Druid
            | (4, 1 | 3 | 4 | 5 | 6 | 11)
            // Undead: Warrior, Rogue, Priest, Death Knight, Mage, Warlock
            | (5, 1 | 4 | 5 | 6 | 8 | 9)
            // Tauren: Warrior, Hunter, Death Knight, Shaman, Druid
            | (6, 1 | 3 | 6 | 7 | 11)
            // Gnome: Warrior, Rogue, Death Knight, Mage, Warlock
            | (7, 1 | 4 | 6 | 8 | 9)
            // Troll: Warrior, Hunter, Rogue, Priest, Death Knight, Shaman, Mage
            | (8, 1 | 3 | 4 | 5 | 6 | 7 | 8)
            // Blood Elf: Paladin, Hunter, Rogue, Priest, Death Knight, Mage, Warlock
            | (10, 2 | 3 | 4 | 5 | 6 | 8 | 9)
            // Draenei: Warrior, Paladin, Hunter, Priest, Death Knight, Shaman, Mage
            | (11, 1 | 2 | 3 | 5 | 6 | 7 | 8)
    )
}

/// Default start position for a `(race, class)` pair from WotLK `playercreateinfo`.
/// Death Knights (`class == 6`) always spawn in Acherus: The Ebon Hold (Map 609).
/// Returns `(map_id, x, y, z, orientation)`.
pub fn start_position_for_race_class_like_cpp(race: u8, class: u8) -> (i32, f32, f32, f32, f32) {
    if class == CLASS_DEATH_KNIGHT_LIKE_CPP {
        return match race {
            1 | 10 => (ACHERUS_MAP_ID_LIKE_CPP, 2355.84, -5664.77, 426.028, 3.65997),
            2 | 3 => (ACHERUS_MAP_ID_LIKE_CPP, 2358.44, -5666.9, 426.023, 3.65997),
            4 | 5 => (ACHERUS_MAP_ID_LIKE_CPP, 2356.21, -5662.21, 426.026, 3.65997),
            6 | 11 => (ACHERUS_MAP_ID_LIKE_CPP, 2358.17, -5663.21, 426.027, 3.65997),
            7 | 8 => (ACHERUS_MAP_ID_LIKE_CPP, 2355.05, -5661.7, 426.026, 3.65997),
            _ => (ACHERUS_MAP_ID_LIKE_CPP, 2355.84, -5664.77, 426.028, 3.65997),
        };
    }
    start_position(race)
}

/// Default zone ID for a `(race, class)` starting position (`playercreateinfo`).
/// Death Knights (`class == 6`) spawn in Zone 4298 (Plaguelands: The Scarlet Enclave).
pub fn start_zone_for_race_class_like_cpp(race: u8, class: u8) -> i32 {
    if class == CLASS_DEATH_KNIGHT_LIKE_CPP {
        return ACHERUS_ZONE_ID_LIKE_CPP;
    }
    start_zone(race)
}

/// Default start position for a race.
/// Returns (map_id, x, y, z, orientation).
pub fn start_position(race: u8) -> (i32, f32, f32, f32, f32) {
    match race {
        1 => (0, -8949.95, -132.493, 83.5312, 0.0),       // Human
        2 => (1, -618.518, -4251.67, 38.718, 0.0),        // Orc
        3 => (0, -6240.32, 331.033, 382.758, 6.17716),    // Dwarf
        4 => (1, 10311.3, 832.463, 1326.41, 5.69632),     // NightElf
        5 => (0, 1676.71, 1678.31, 121.67, 2.70526),      // Undead
        6 => (1, -2917.58, -257.98, 52.9968, 0.0),        // Tauren
        7 => (0, -6240.32, 331.033, 382.758, 0.0),        // Gnome
        8 => (1, -618.518, -4251.67, 38.718, 0.0),        // Troll
        10 => (530, 10349.6, -6357.29, 33.4026, 5.31605), // BloodElf
        11 => (530, -3961.64, -13931.2, 100.615, 2.08364), // Draenei
        22 => (0, -8949.95, -132.493, 83.5312, 0.0),      // Worgen → Human
        _ => (0, -8949.95, -132.493, 83.5312, 0.0),       // Default: Human
    }
}

/// Default zone ID for a starting position.
#[cfg_attr(not(test), allow(dead_code))]
pub fn start_zone(race: u8) -> i32 {
    match race {
        1 | 22 => 12, // Human / Worgen: Elwynn Forest
        2 | 8 => 14,  // Orc / Troll: Durotar
        3 | 7 => 1,   // Dwarf / Gnome: Dun Morogh
        4 => 141,     // NightElf: Teldrassil
        5 => 85,      // Undead: Tirisfal Glades
        6 => 215,     // Tauren: Mulgore
        10 => 3430,   // BloodElf: Eversong Woods
        11 => 3524,   // Draenei: Azuremyst Isle
        _ => 12,
    }
}

/// Default starting health and mana for a level 1 character by class.
pub fn default_health_mana(class: u8) -> (u32, u32) {
    match class {
        1 => (50, 0),   // Warrior — no mana
        2 => (52, 79),  // Paladin
        3 => (46, 85),  // Hunter (uses focus at high level, mana at 1)
        4 => (45, 0),   // Rogue — no mana
        5 => (52, 160), // Priest
        6 => (130, 0),  // Death Knight — no mana (runic power)
        7 => (47, 73),  // Shaman
        8 => (42, 200), // Mage
        9 => (43, 200), // Warlock
        11 => (54, 60), // Druid
        _ => (50, 100), // Default
    }
}

pub fn max_health_u32_like_cpp(max_health: i64) -> u32 {
    wow_world_inventory::max_health_u32_like_cpp(max_health)
}

pub fn restored_saved_health_like_cpp(saved_health: Option<u32>, max_health: i64) -> i64 {
    let max_health = max_health_u32_like_cpp(max_health);
    saved_health
        .map(|health| i64::from(health.min(max_health)))
        .unwrap_or(i64::from(max_health))
}

pub fn default_character_power1_like_cpp(class: u8, mana: u32) -> u32 {
    match primary_power_type_for_class_like_cpp(class) {
        PowerType::Energy => 100,
        _ => mana,
    }
}
