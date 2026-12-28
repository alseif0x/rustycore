// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-field Player transitions that C++ also keeps on the object itself.
//!
//! Each one is a named C++ member function over one field, and each was reached
//! here by opening the Player's gameplay state from the session instead.

use super::*;
use crate::PlayerHomebindLikeCpp;

impl Player {
    /// C++ `Player::SetHomebind` (Player.h:2439).
    pub fn set_homebind_like_cpp(&mut self, homebind: PlayerHomebindLikeCpp) {
        self.gameplay_state_mut().homebind = Some(homebind);
    }

    /// C++ `Unit::SetPetGUID` (Unit.h:1142), which writes the pet summon slot.
    pub fn set_pet_guid_like_cpp(&mut self, pet_guid: Option<ObjectGuid>) {
        self.gameplay_state_mut().pet_guid = pet_guid;
    }

    /// C++ `Player::ActivatePvpItemLevels` (Player.h:2500) over
    /// `_usePvpItemLevels` (Player.h:3143).
    pub fn activate_pvp_item_levels_like_cpp(&mut self, activate: bool) {
        self.gameplay_state_mut().using_pvp_item_levels = activate;
    }

    /// C++ `Player::_questRewardedTalentPoints` (Player.h:1120), which the
    /// quest reward accumulates by the quest's skill points
    /// (`Player::RewardQuest`, Player.cpp:14791, and the load-time replay at
    /// Player.cpp:18771) and the talent total reads back (Player.cpp:26358).
    /// C++ adds into a `uint32`; the saturating add preserves the existing
    /// RustyCore behavior at the boundary rather than wrapping.
    pub fn add_quest_rewarded_talent_points_like_cpp(&mut self, points: u32) {
        let rewarded = &mut self.gameplay_state_mut().quest_rewarded_talent_points;
        *rewarded = rewarded.saturating_add(points);
    }

    pub fn player_data_changes_mask(&self) -> &UpdateMask {
        &self.player_data_changes
    }

    pub fn active_player_data_changes_mask(&self) -> &UpdateMask {
        &self.active_player_data_changes
    }

    pub fn clear_player_data_changes(&mut self) {
        self.player_data_changes.reset_all();
        self.reset_quest_log_change_masks_like_cpp();
    }

    pub fn clear_active_player_data_changes(&mut self) {
        self.active_player_data_changes.reset_all();
        self.rest_info_change_masks = [0; 2];
        self.active_data.self_res_spells_update_mask =
            Some(vec![0; self.active_data.self_res_spells.len().div_ceil(32)]);
    }

    pub fn clear_data_changes(&mut self) {
        self.clear_player_data_changes();
        self.clear_active_player_data_changes();
        self.unit.clear_unit_data_changes();
        self.unit.world_mut().object_mut().clear_update_mask(false);
    }

    pub fn set_selection(&mut self, guid: ObjectGuid) {
        self.unit.set_target(guid);
    }

    pub const fn inebriation_like_cpp(&self) -> u8 {
        self.data.inebriation
    }

    pub fn set_inebriation_like_cpp(&mut self, value: u8) {
        self.set_player_u8(PLAYER_DATA_INEBRIATION_BIT, value.min(100), |data| {
            &mut data.inebriation
        });
    }

    pub fn set_player_flag(&mut self, flag: u32) {
        self.replace_all_player_flags(self.data.player_flags | flag);
    }

    pub fn remove_player_flag(&mut self, flag: u32) {
        self.replace_all_player_flags(self.data.player_flags & !flag);
    }

    pub fn has_player_flag(&self, flag: u32) -> bool {
        (self.data.player_flags & flag) != 0
    }

    pub fn set_player_flag_ex(&mut self, flag: u32) {
        self.replace_all_player_flags_ex(self.data.player_flags_ex | flag);
    }

    pub fn remove_player_flag_ex(&mut self, flag: u32) {
        self.replace_all_player_flags_ex(self.data.player_flags_ex & !flag);
    }

    pub fn has_player_flag_ex(&self, flag: u32) -> bool {
        (self.data.player_flags_ex & flag) != 0
    }

    pub fn set_primary_specialization(&mut self, spec: u32) {
        self.set_player_u32(PLAYER_DATA_CURRENT_SPEC_ID_BIT, spec, |data| {
            &mut data.current_spec_id
        });
    }

    pub fn set_farsight_object_like_cpp(&mut self, guid: ObjectGuid) {
        self.set_active_guid(ACTIVE_PLAYER_DATA_FARSIGHT_OBJECT_BIT, guid, |data| {
            &mut data.farsight_object
        });
        self.unit_mut()
            .set_seer_can_always_see_target_guid_like_cpp(guid);
    }

    pub fn set_honor_like_cpp(&mut self, honor: i32) {
        self.set_active_i32_in_section(
            ACTIVE_PLAYER_DATA_HONOR_PARENT_BIT,
            ACTIVE_PLAYER_DATA_HONOR_BIT,
            honor,
            |data| &mut data.honor,
        );
    }

    pub fn set_free_primary_professions(&mut self, points: u16) {
        self.set_active_i32(
            ACTIVE_PLAYER_DATA_CHARACTER_POINTS_BIT,
            i32::from(points),
            |data| &mut data.character_points,
        );
    }

    /// Set C++ `UF::ActivePlayerData::CharacterPoints` without narrowing the
    /// signed update-field value used by talent initialization.
    pub fn set_character_points_like_cpp(&mut self, points: i32) {
        self.set_active_i32(ACTIVE_PLAYER_DATA_CHARACTER_POINTS_BIT, points, |data| {
            &mut data.character_points
        });
    }

    pub fn changed_object_type_mask(&self, include_active_player: bool) -> u32 {
        self.unit.changed_object_type_mask()
            | if self.player_data_changes.is_any_set() {
                1 << TYPEID_PLAYER
            } else {
                0
            }
            | if include_active_player && self.active_player_data_changes.is_any_set() {
                1 << TYPEID_ACTIVE_PLAYER
            } else {
                0
            }
    }

    pub(crate) fn set_player_u32(
        &mut self,
        bit: usize,
        value: u32,
        field: impl FnOnce(&mut PlayerDataValues) -> &mut u32,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_player_data(bit);
        }
    }

    pub(super) fn set_player_i32(
        &mut self,
        bit: usize,
        value: i32,
        field: impl FnOnce(&mut PlayerDataValues) -> &mut i32,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_player_data(bit);
        }
    }

    pub(super) fn set_player_u8(
        &mut self,
        bit: usize,
        value: u8,
        field: impl FnOnce(&mut PlayerDataValues) -> &mut u8,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_player_data(bit);
        }
    }

    pub(super) fn set_active_u64(
        &mut self,
        bit: usize,
        value: u64,
        field: impl FnOnce(&mut ActivePlayerDataValues) -> &mut u64,
    ) {
        let target = field(&mut self.active_data);
        if *target != value {
            *target = value;
            self.mark_active_player_data(bit);
        }
    }

    pub(super) fn set_active_i32(
        &mut self,
        bit: usize,
        value: i32,
        field: impl FnOnce(&mut ActivePlayerDataValues) -> &mut i32,
    ) {
        let target = field(&mut self.active_data);
        if *target != value {
            *target = value;
            self.mark_active_player_data(bit);
        }
    }

    pub(super) fn set_active_i32_in_section(
        &mut self,
        parent_bit: usize,
        bit: usize,
        value: i32,
        field: impl FnOnce(&mut ActivePlayerDataValues) -> &mut i32,
    ) {
        let target = field(&mut self.active_data);
        if *target != value {
            *target = value;
            self.mark_active_player_data_section(parent_bit, bit);
        }
    }

    pub(super) fn set_active_u8(
        &mut self,
        bit: usize,
        value: u8,
        field: impl FnOnce(&mut ActivePlayerDataValues) -> &mut u8,
    ) {
        let target = field(&mut self.active_data);
        if *target != value {
            *target = value;
            self.mark_active_player_data(bit);
        }
    }

    fn queue_object_update(&mut self) {
        self.unit
            .world_mut()
            .object_mut()
            .add_to_object_update_if_needed();
    }

    pub(super) fn mark_player_data(&mut self, bit: usize) {
        self.player_data_changes.set(PLAYER_DATA_PARENT_BIT);
        self.player_data_changes.set(bit);
        self.queue_object_update();
    }

    pub(super) fn mark_player_data_array(
        &mut self,
        parent_bit: usize,
        first_element_bit: usize,
        index: usize,
    ) {
        self.player_data_changes.set(parent_bit);
        self.player_data_changes.set(first_element_bit + index);
        self.queue_object_update();
    }

    pub(super) fn mark_active_player_data(&mut self, bit: usize) {
        // C++ `UF::ActivePlayerData` scalar sections (`UpdateFields.h:614-740`):
        // 1..=37 -> 0, 39..=69 -> 38, 71..=101 -> 70, 103..=123 -> 102.
        let parent_bit = match bit {
            39..=69 => 38,
            71..=101 => 70,
            103..=123 => 102,
            _ => ACTIVE_PLAYER_DATA_PARENT_BIT,
        };
        self.active_player_data_changes.set(parent_bit);
        self.active_player_data_changes.set(bit);
        self.queue_object_update();
    }

    pub(super) fn mark_active_player_data_section(&mut self, parent_bit: usize, bit: usize) {
        self.active_player_data_changes
            .set(ACTIVE_PLAYER_DATA_PARENT_BIT);
        self.active_player_data_changes.set(parent_bit);
        self.active_player_data_changes.set(bit);
        self.queue_object_update();
    }

    pub(super) fn mark_active_player_data_array(
        &mut self,
        parent_bit: usize,
        first_element_bit: usize,
        index: usize,
    ) {
        self.active_player_data_changes.set(parent_bit);
        self.active_player_data_changes
            .set(first_element_bit + index);
        self.queue_object_update();
    }
}
