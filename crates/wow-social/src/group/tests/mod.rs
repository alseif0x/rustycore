#![cfg(test)]

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use wow_core::{ObjectGuid, Position};
use wow_data::DifficultyStore;

use super::*;

impl GroupDifficultyValidatorLikeCpp for DifficultyStore {
    fn check_loaded_dungeon_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        DifficultyStore::check_loaded_dungeon_difficulty_id_like_cpp(self, difficulty)
    }
    fn check_loaded_raid_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        DifficultyStore::check_loaded_raid_difficulty_id_like_cpp(self, difficulty)
    }
    fn check_loaded_legacy_raid_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        DifficultyStore::check_loaded_legacy_raid_difficulty_id_like_cpp(self, difficulty)
    }
}

mod leader_looter;
mod load_db;
mod membership;
mod ready_check;
mod target_icons;
