//! GameObject template, loot and runtime state operations, part 2 of 2.
//!
//! The inherent `GameObject` impl is divided by responsibility under
//! #636; every method keeps its original body.

use super::*;

impl GameObject {
    pub const fn linked_trap_guid_like_cpp(&self) -> ObjectGuid {
        self.linked_trap_guid
    }
    pub fn set_linked_trap_like_cpp(&mut self, linked_trap_guid: ObjectGuid) {
        self.linked_trap_guid = linked_trap_guid;
    }
    /// Represented `GAMEOBJECT_BYTES_1` animation progress used by
    /// `GameObject::GetGoAnimProgress()` in bounded map-owned update seams.
    ///
    /// C++ anchor: `GameObject.cpp:951-1132` passes `GameObjectData::animprogress`
    /// through `GameObject::Create(..., animProgress, ...)` and calls
    /// `SetGoAnimProgress(...)` for the represented create branches here.
    pub const fn go_anim_progress_like_cpp(&self) -> u8 {
        self.go_anim_progress_like_cpp
    }
    pub fn set_go_anim_progress_like_cpp(&mut self, progress: u8) {
        self.go_anim_progress_like_cpp = progress;
    }
    /// Explicit represented baseline for the flags restored by
    /// `GameObject::Update` after `SendGameObjectDespawn()`.
    ///
    /// This is not a full `GameObjectOverride` runtime. It is populated from the
    /// lifecycle/template flags when available or by tests/callers with explicit
    /// source evidence; absent source means no represented restore should clobber
    /// current runtime flags.
    pub const fn represented_baseline_flags_like_cpp(&self) -> Option<u32> {
        self.represented_baseline_flags_like_cpp
    }
    pub fn set_represented_baseline_flags_like_cpp(&mut self, flags: Option<u32>) {
        self.represented_baseline_flags_like_cpp = flags;
    }
    pub fn restore_represented_baseline_flags_like_cpp(&mut self) -> bool {
        if let Some(flags) = self.represented_baseline_flags_like_cpp {
            self.set_flags(flags);
            true
        } else {
            false
        }
    }
    pub const fn owner_guid(&self) -> ObjectGuid {
        self.data.created_by
    }
    /// Bounded local representation of TrinityCore `GameObject::SetOwnerGUID` (`GameObject.h:227-237`).
    pub fn set_owner_guid_like_cpp(&mut self, owner_guid: ObjectGuid) {
        self.spawned_by_default = false;
        self.set_created_by(owner_guid);
    }
    pub fn clear_owner_guid_like_cpp(&mut self) {
        self.set_owner_guid_like_cpp(ObjectGuid::EMPTY);
    }
    pub fn init_extra_lifecycle_like_cpp(
        &mut self,
        template_data: &GameObjectTemplateData,
        seed_guid: ObjectGuid,
    ) {
        self.extra_lifecycle_like_cpp.max_charges = template_data.get_charges_like_cpp();
        self.extra_lifecycle_like_cpp.fishing_hole_use_source =
            template_data.fishing_hole_use_source_like_cpp();
        self.extra_lifecycle_like_cpp.fishing_hole_max_opens = 0;
        if self
            .extra_lifecycle_like_cpp
            .fishing_hole_use_source
            .is_some()
        {
            let _ = self.roll_fishing_hole_max_opens_like_cpp(seed_guid.counter() as u64);
        }
    }
    pub const fn fishing_hole_use_source_like_cpp(&self) -> Option<FishingHoleUseSource> {
        self.extra_lifecycle_like_cpp.fishing_hole_use_source
    }
    pub fn set_fishing_hole_use_source_like_cpp(&mut self, source: Option<FishingHoleUseSource>) {
        self.extra_lifecycle_like_cpp.fishing_hole_use_source = source;
    }
    pub const fn fishing_hole_max_opens_like_cpp(&self) -> u32 {
        self.extra_lifecycle_like_cpp.fishing_hole_max_opens
    }
    pub fn set_fishing_hole_max_opens_like_cpp(&mut self, max_opens: u32) {
        self.extra_lifecycle_like_cpp.fishing_hole_max_opens = max_opens;
    }
    /// C++ `GameObject.cpp:1061, 1375`: `urand(fishingHole.minRestock, fishingHole.maxRestock)`.
    pub fn roll_fishing_hole_max_opens_like_cpp(&mut self, seed: u64) -> u32 {
        let Some(src) = self.extra_lifecycle_like_cpp.fishing_hole_use_source else {
            return self.extra_lifecycle_like_cpp.fishing_hole_max_opens;
        };
        let lo = src.min_restock.min(src.max_restock);
        let hi = src.min_restock.max(src.max_restock);
        let span = u64::from(hi.saturating_sub(lo)).saturating_add(1);
        let mixed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407)
            ^ ((self.world.object().guid().counter() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let rolled = lo.saturating_add((mixed % span) as u32);
        self.extra_lifecycle_like_cpp.fishing_hole_max_opens = rolled;
        rolled
    }
    pub const fn max_charges_like_cpp(&self) -> u32 {
        self.extra_lifecycle_like_cpp.max_charges
    }
    pub fn set_max_charges_like_cpp(&mut self, max_charges: u32) {
        self.extra_lifecycle_like_cpp.max_charges = max_charges;
    }
    pub fn set_prev_go_state_like_cpp(&mut self, state: GoState) {
        self.prev_go_state = state;
    }
    /// C++ `GameObject::SwitchDoorOrButton` (`GameObject.cpp:2488-2499`).
    pub fn switch_door_or_button_like_cpp(&mut self, activate: bool, alternative: bool) {
        if activate {
            self.set_flags(self.data.flags | GO_FLAG_IN_USE);
        } else {
            self.set_flags(self.data.flags & !GO_FLAG_IN_USE);
        }
        if self.data.state == GoState::Ready as i8 {
            self.set_go_state(if alternative {
                GoState::Destroyed
            } else {
                GoState::Active
            });
        } else {
            self.set_go_state(GoState::Ready);
        }
    }
    /// C++ `GameObject::UseDoorOrButton` (`GameObject.cpp:2308-2320`).
    pub fn use_door_or_button_like_cpp(
        &mut self,
        time_to_restore_ms: u32,
        alternative: bool,
        user: Option<ObjectGuid>,
        now_ms: i64,
    ) -> bool {
        if self.loot_state != LootState::Ready {
            return false;
        }
        let current_state = match self.data.state {
            0 => GoState::Active,
            2 => GoState::Destroyed,
            24 => GoState::TransportActive,
            25 => GoState::TransportStopped,
            _ => GoState::Ready,
        };
        self.prev_go_state = current_state;
        self.switch_door_or_button_like_cpp(true, alternative);
        self.set_loot_state(LootState::Activated, user);
        self.cooldown_time = if time_to_restore_ms > 0 {
            now_ms.saturating_add(i64::from(time_to_restore_ms))
        } else {
            0
        };
        true
    }
    /// C++ `GameObject::ResetDoorOrButton` (`GameObject.cpp:2296-2306`).
    pub fn reset_door_or_button_like_cpp(&mut self) -> bool {
        if matches!(
            self.loot_state,
            LootState::Ready | LootState::JustDeactivated
        ) {
            return false;
        }
        self.set_flags(self.data.flags & !GO_FLAG_IN_USE);
        self.set_go_state(self.prev_go_state);
        self.set_loot_state(LootState::JustDeactivated, None);
        self.cooldown_time = 0;
        true
    }
    /// C++ `GameObject::Use` non-multi-interact `GAMEOBJECT_TYPE_GOOBER` transition
    /// (`GameObject.cpp:2796-2805`).
    pub fn use_goober_like_cpp(
        &mut self,
        user: ObjectGuid,
        source: GooberUseSource,
        now_ms: i64,
    ) -> bool {
        self.set_flags(self.data.flags | GO_FLAG_IN_USE);
        self.set_loot_state(LootState::Activated, Some(user));
        self.goober_use_source_like_cpp = Some(source);
        if source.custom_anim == 0 {
            self.set_go_state(GoState::Active);
        }
        self.cooldown_time = now_ms.saturating_add(i64::from(source.auto_close_ms));
        true
    }
    pub fn set_path_progress_for_client(&mut self, progress: f32) {
        let had_dynamic_flags_change = self
            .world
            .object()
            .changed_fields()
            .contains(ObjectChangedFields::DYNAMIC_FLAGS);
        let path_progress = (progress.clamp(0.0, 1.0) * 65_535.0) as u32;
        let dynamic_flags = (self.world.object().dynamic_flags() & 0xFFFF) | (path_progress << 16);

        if had_dynamic_flags_change {
            self.world
                .object_mut()
                .replace_all_dynamic_flags(dynamic_flags);
        } else {
            self.world
                .object_mut()
                .replace_all_dynamic_flags_suppressed(dynamic_flags);
        }
    }
    pub fn changed_object_type_mask(&self) -> u32 {
        self.world.object().changed_object_type_mask()
            | if self.game_object_data_changes.is_any_set() {
                1 << TYPEID_GAME_OBJECT
            } else {
                0
            }
    }
    pub fn values_update(&self) -> GameObjectValuesUpdate {
        let object_update = self.world.object().values_update();
        GameObjectValuesUpdate {
            changed_object_type_mask: self.changed_object_type_mask(),
            object_data: object_update.object_data,
            game_object_data: self.game_object_data_changes.is_any_set().then(|| {
                GameObjectDataUpdate {
                    mask: self.game_object_data_changes.clone(),
                    values: self.data,
                }
            }),
        }
    }
    pub(super) fn set_u32_field(
        &mut self,
        bit: usize,
        value: u32,
        field: impl FnOnce(&mut GameObjectDataValues) -> &mut u32,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_game_object_data(bit);
        }
    }
    pub(super) fn set_i32_field(
        &mut self,
        bit: usize,
        value: i32,
        field: impl FnOnce(&mut GameObjectDataValues) -> &mut i32,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_game_object_data(bit);
        }
    }
    pub(super) fn set_i8_field(
        &mut self,
        bit: usize,
        value: i8,
        field: impl FnOnce(&mut GameObjectDataValues) -> &mut i8,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_game_object_data(bit);
        }
    }
    pub(super) fn set_u8_field(
        &mut self,
        bit: usize,
        value: u8,
        field: impl FnOnce(&mut GameObjectDataValues) -> &mut u8,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_game_object_data(bit);
        }
    }
    pub(super) fn set_guid_field(
        &mut self,
        bit: usize,
        value: ObjectGuid,
        field: impl FnOnce(&mut GameObjectDataValues) -> &mut ObjectGuid,
    ) {
        let target = field(&mut self.data);
        if *target != value {
            *target = value;
            self.mark_game_object_data(bit);
        }
    }
    pub(super) fn mark_game_object_data(&mut self, bit: usize) {
        self.game_object_data_changes
            .set(GAME_OBJECT_DATA_PARENT_BIT);
        self.game_object_data_changes.set(bit);
    }
}
