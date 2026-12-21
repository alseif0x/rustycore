// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit PvP, health, power, virtual-item, and values-update methods.

use super::super::*;

impl Unit {
    pub fn has_pvp_flag_like_cpp(&self, flags: UnitPvpFlags) -> bool {
        self.pvp_flags_like_cpp().intersects(flags)
    }
    pub fn is_pvp_like_cpp(&self) -> bool {
        self.has_pvp_flag_like_cpp(UnitPvpFlags::PVP)
    }
    pub fn is_ffa_pvp_like_cpp(&self) -> bool {
        self.has_pvp_flag_like_cpp(UnitPvpFlags::FFA_PVP)
    }
    pub fn is_in_sanctuary_like_cpp(&self) -> bool {
        self.has_pvp_flag_like_cpp(UnitPvpFlags::SANCTUARY)
    }
    pub fn set_health(&mut self, mut value: u64) {
        if matches!(self.death_state, DeathState::JustDied | DeathState::Corpse) {
            value = 0;
        } else if self.world().object().type_id() == TypeId::Player
            && self.death_state == DeathState::Dead
        {
            value = 1;
        } else if value > self.data.max_health {
            value = self.data.max_health;
        }
        let health_before = self.data.health;
        self.set_u64_field(UNIT_DATA_HEALTH_BIT, value, |data| &mut data.health);
        if self.data.health != health_before {
            self.advance_health_state_revision_like_cpp();
            self.subsystems
                .auras
                .record_health_change_transition_like_cpp(health_before, self.data.health);
        }
    }
    pub fn set_max_health(&mut self, mut value: u64) {
        if value == 0 {
            value = 1;
        }
        let current = self.data.health;
        let max_health_before = self.data.max_health;
        self.set_u64_field(UNIT_DATA_MAX_HEALTH_BIT, value, |data| &mut data.max_health);
        if self.data.max_health != max_health_before {
            self.advance_health_state_revision_like_cpp();
        }
        if value < current {
            self.set_health(value);
        }
    }
    pub fn set_wild_battle_pet_level_like_cpp(&mut self, level: u32) {
        self.set_i32_field(UNIT_DATA_WILD_BATTLE_PET_LEVEL_BIT, level as i32, |data| {
            &mut data.wild_battle_pet_level
        });
    }
    pub fn set_power_index(&mut self, power: PowerType, index: Option<usize>) {
        if let Some(slot) = power_slot(power) {
            self.power_index[slot] = index.filter(|value| *value < MAX_POWERS_PER_CLASS);
        }
    }
    pub fn get_power_index(&self, power: PowerType) -> Option<usize> {
        power_slot(power).and_then(|slot| self.power_index[slot])
    }
    pub fn get_power(&self, power: PowerType) -> i32 {
        self.get_power_index(power)
            .map(|index| self.data.power[index])
            .unwrap_or(0)
    }
    pub fn get_max_power(&self, power: PowerType) -> i32 {
        self.get_power_index(power)
            .map(|index| self.data.max_power[index])
            .unwrap_or(0)
    }
    pub fn get_create_mana_like_cpp(&self) -> i32 {
        self.data.base_mana
    }
    pub fn set_create_mana_like_cpp(&mut self, value: i32) {
        self.set_i32_field(UNIT_DATA_BASE_MANA_BIT, value.max(0), |data| {
            &mut data.base_mana
        });
    }
    pub fn set_power(&mut self, power: PowerType, mut value: i32) {
        let Some(index) = self.get_power_index(power) else {
            return;
        };
        let max = self.data.max_power[index];
        if value > max {
            value = max;
        }
        let power_before = self.data.power[index];
        if power_before != value {
            self.data.power[index] = value;
            self.mark_unit_data_array(UNIT_DATA_POWER_PARENT_BIT, UNIT_DATA_POWER_FIRST_BIT, index);
            self.subsystems
                .auras
                .record_power_change_transition_like_cpp(power, power_before, value);
        }
    }
    /// Unit.cpp:9287-9306 marks supported power even when unchanged; its
    /// immediate power packet is independent of object update admission. Queue
    /// the values update only when the clamped canonical value changes.
    pub fn set_power_for_native_transition_like_cpp(&mut self, power: PowerType, value: i32) {
        let Some(index) = self.get_power_index(power) else {
            return;
        };
        let max = self.data.max_power[index];
        let value = value.min(max);
        let power_before = self.data.power[index];
        let changed = power_before != value;
        self.data.power[index] = value;
        self.unit_data_changes.set(UNIT_DATA_POWER_PARENT_BIT);
        self.unit_data_changes
            .set(UNIT_DATA_POWER_FIRST_BIT + index);
        if changed {
            self.world_mut()
                .object_mut()
                .add_to_object_update_if_needed();
            self.subsystems
                .auras
                .record_power_change_transition_like_cpp(power, power_before, value);
        }
    }
    /// C++ `Player::Regenerate` throttled write: `SetUpdateFieldValue` for
    /// `UnitData::Power` followed by `ClearChanged` inside
    /// `Object::DoWithSuppressingObjectUpdates` (`Player.cpp:1813-1820`).
    ///
    /// The value stays current for `GetPower`, but the element is not left in
    /// the change mask and the object is not queued, so no power packet is sent
    /// before the two-second publication boundary.
    pub fn set_power_suppressing_object_update_like_cpp(
        &mut self,
        power: PowerType,
        mut value: i32,
    ) {
        let Some(index) = self.get_power_index(power) else {
            return;
        };
        let max = self.data.max_power[index];
        if value > max {
            value = max;
        }
        let power_before = self.data.power[index];
        self.data.power[index] = value;
        if power_before != value {
            self.subsystems
                .auras
                .record_power_change_transition_like_cpp(power, power_before, value);
        }
    }
    pub fn set_max_power(&mut self, power: PowerType, value: i32) {
        let Some(index) = self.get_power_index(power) else {
            return;
        };
        let current = self.data.power[index];
        if self.data.max_power[index] != value {
            self.data.max_power[index] = value;
            self.mark_unit_data_array(
                UNIT_DATA_POWER_PARENT_BIT,
                UNIT_DATA_MAX_POWER_FIRST_BIT,
                index,
            );
        }
        if value < current {
            self.set_power(power, value);
        }
    }
    pub fn replace_create_power_arrays_like_cpp(
        &mut self,
        power: [i32; MAX_POWERS_PER_CLASS],
        max_power: [i32; MAX_POWERS_PER_CLASS],
    ) {
        for index in 0..MAX_POWERS_PER_CLASS {
            if self.data.power[index] != power[index] {
                self.data.power[index] = power[index];
                self.mark_unit_data_array(
                    UNIT_DATA_POWER_PARENT_BIT,
                    UNIT_DATA_POWER_FIRST_BIT,
                    index,
                );
            }
            if self.data.max_power[index] != max_power[index] {
                self.data.max_power[index] = max_power[index];
                self.mark_unit_data_array(
                    UNIT_DATA_POWER_PARENT_BIT,
                    UNIT_DATA_MAX_POWER_FIRST_BIT,
                    index,
                );
            }
        }
    }
    pub fn set_virtual_item(&mut self, index: usize, visible: Option<VisibleItemValues>) {
        if index >= MAX_ATTACK {
            return;
        }

        let value = visible.unwrap_or_default();
        if self.data.virtual_items[index] != value {
            self.data.virtual_items[index] = value;
            self.mark_unit_data_array(
                UNIT_DATA_VIRTUAL_ITEMS_PARENT_BIT,
                UNIT_DATA_VIRTUAL_ITEMS_FIRST_BIT,
                index,
            );
        }
    }
    pub fn mark_virtual_item_changed(&mut self, index: usize) {
        if index >= MAX_ATTACK {
            return;
        }

        self.mark_unit_data_array(
            UNIT_DATA_VIRTUAL_ITEMS_PARENT_BIT,
            UNIT_DATA_VIRTUAL_ITEMS_FIRST_BIT,
            index,
        );
    }
    pub fn changed_object_type_mask(&self) -> u32 {
        self.world.object().changed_object_type_mask()
            | if self.unit_data_changes.is_any_set() {
                1 << TYPEID_UNIT
            } else {
                0
            }
    }
    /// Unit.cpp:469-476 maintains these six states only during an alive Unit update.
    pub fn update_health_aura_states_like_cpp(&mut self) {
        if !self.is_alive() {
            return;
        }
        const HEALTH_STATES: u32 = 0x00D0_1022;
        let health_states = crate::Creature::health_aura_state_like_cpp(
            self.data.health,
            self.data.max_health,
            true,
        );
        let previous = self.subsystems.auras.aura_state_mask;
        let current = (previous & !HEALTH_STATES) | health_states;
        if previous != current {
            for state in [2, 6, 13, 21, 23, 24] {
                let mask = 1_u32 << (state - 1);
                if (previous ^ current) & mask != 0 {
                    self.subsystems
                        .auras
                        .modify_aura_state(state, current & mask != 0);
                }
            }
            self.mark_unit_data_nested(UNIT_DATA_STAND_STATE_PARENT_BIT, UNIT_DATA_AURA_STATE_BIT);
        }
    }

    pub fn values_update(&self) -> UnitValuesUpdate {
        let object_update = self.world.object().values_update();
        UnitValuesUpdate {
            changed_object_type_mask: self.changed_object_type_mask(),
            object_data: object_update.object_data,
            unit_data: self.unit_data_changes.is_any_set().then(|| UnitDataUpdate {
                mask: self.unit_data_changes.clone(),
                values: self.data,
                aura_state: self
                    .subsystems
                    .auras
                    .build_aura_state_update_for_target(self.world.object().guid()),
                aura_state_per_caster: self
                    .subsystems
                    .auras
                    .aura_state_per_caster_contributions_like_cpp(),
            }),
        }
    }
    pub(in crate::unit) fn set_u64_field(
        &mut self,
        bit: usize,
        value: u64,
        field: impl FnOnce(&mut UnitDataValues) -> &mut u64,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_unit_data(bit);
        }
    }
    pub(in crate::unit) fn set_i32_field(
        &mut self,
        bit: usize,
        value: i32,
        field: impl FnOnce(&mut UnitDataValues) -> &mut i32,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_unit_data(bit);
        }
    }
    pub(in crate::unit) fn set_u32_field(
        &mut self,
        bit: usize,
        value: u32,
        field: impl FnOnce(&mut UnitDataValues) -> &mut u32,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_unit_data(bit);
        }
    }
    pub(in crate::unit) fn set_u8_field(
        &mut self,
        bit: usize,
        value: u8,
        field: impl FnOnce(&mut UnitDataValues) -> &mut u8,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_unit_data(bit);
        }
    }
    pub(in crate::unit) fn set_guid_field(
        &mut self,
        bit: usize,
        value: ObjectGuid,
        field: impl FnOnce(&mut UnitDataValues) -> &mut ObjectGuid,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_unit_data(bit);
        }
    }
}
