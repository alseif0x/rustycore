// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Client-visible GUIDs and update-field publication.

use super::*;

const ACTIVE_PLAYER_DATA_LOCAL_FLAGS_PARENT_BIT: usize = 38;
const ACTIVE_PLAYER_DATA_LOCAL_FLAGS_BIT: usize = 69;
const ACTIVE_PLAYER_DATA_TRANSPORT_SERVER_TIME_PARENT_BIT: usize = 102;
const ACTIVE_PLAYER_DATA_TRANSPORT_SERVER_TIME_BIT: usize = 118;
const PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME_BIT: u32 = 0x0000_8000;

impl Player {
    fn mark_active_pair(&mut self, parent: usize, bit: usize, changed: bool) {
        self.active_player_data_changes.set(parent);
        self.active_player_data_changes.set(bit);
        if changed {
            self.unit
                .world_mut()
                .object_mut()
                .add_to_object_update_if_needed();
        }
    }

    /// Player.h:2760 / UpdateField.h:262 marks LocalFlags even on a no-op.
    pub fn set_player_local_flags_like_cpp(&mut self, flags: u32) {
        let previous = self.gameplay_state.active_local_flags;
        self.gameplay_state.active_local_flags |= flags;
        if (flags & PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME_BIT) != 0 {
            self.unit.set_seer_can_never_see_target_like_cpp(false);
        }
        self.mark_active_pair(
            ACTIVE_PLAYER_DATA_LOCAL_FLAGS_PARENT_BIT,
            ACTIVE_PLAYER_DATA_LOCAL_FLAGS_BIT,
            self.gameplay_state.active_local_flags != previous,
        );
    }

    pub fn remove_player_local_flags_like_cpp(&mut self, flags: u32) {
        let previous = self.gameplay_state.active_local_flags;
        self.gameplay_state.active_local_flags &= !flags;
        if (flags & PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME_BIT) != 0 {
            self.unit.set_seer_can_never_see_target_like_cpp(true);
        }
        self.mark_active_pair(
            ACTIVE_PLAYER_DATA_LOCAL_FLAGS_PARENT_BIT,
            ACTIVE_PLAYER_DATA_LOCAL_FLAGS_BIT,
            self.gameplay_state.active_local_flags != previous,
        );
    }

    /// Player.h:2772 / UpdateFields.h:734 (`UpdateField<int32, 102, 118> TransportServerTime`).
    pub fn set_transport_server_time_like_cpp(&mut self, transport_server_time: i32) {
        let previous = self.gameplay_state.active_transport_server_time;
        self.gameplay_state.active_transport_server_time = transport_server_time;
        self.mark_active_pair(
            ACTIVE_PLAYER_DATA_TRANSPORT_SERVER_TIME_PARENT_BIT,
            ACTIVE_PLAYER_DATA_TRANSPORT_SERVER_TIME_BIT,
            self.gameplay_state.active_transport_server_time != previous,
        );
    }

    /// C++ RemovePlayerFlag marks the native UpdateField even for an absent flag.
    pub fn remove_player_flags_like_cpp(&mut self, flags: u32) {
        let previous = self.data.player_flags;
        self.data.player_flags &= !flags;
        self.player_data_changes.set(PLAYER_DATA_PARENT_BIT);
        self.player_data_changes.set(PLAYER_DATA_FLAGS_BIT);
        if self.data.player_flags != previous {
            self.unit
                .world_mut()
                .object_mut()
                .add_to_object_update_if_needed();
        }
    }

    pub fn sync_farsight_visibility_detection_like_cpp(&mut self) {
        let farsight_object = self.active_data.farsight_object;
        self.unit_mut()
            .set_seer_can_always_see_target_guid_like_cpp(farsight_object);
    }

    /// C++ `Player::GetUpdateFieldFlagsFor` (`Player.cpp:3610-3617`, `Player.cpp:2139`).
    pub fn update_field_flags_for_like_cpp(
        &self,
        target_guid: ObjectGuid,
        same_group: bool,
    ) -> crate::UpdateFieldVisibilityFlags {
        let mut flags = self.unit.update_field_flags_for_like_cpp(target_guid);
        if !target_guid.is_empty() && (self.guid() == target_guid || same_group) {
            flags |= crate::UpdateFieldVisibilityFlags::PARTY_MEMBER;
        }
        flags
    }

    pub fn values_update(&self, include_active_player: bool) -> PlayerValuesUpdate {
        let unit_update = self.unit.values_update();
        PlayerValuesUpdate {
            changed_object_type_mask: self.changed_object_type_mask(include_active_player),
            object_data: unit_update.object_data,
            unit_data: unit_update.unit_data,
            player_data: self
                .player_data_changes
                .is_any_set()
                .then(|| PlayerDataUpdate {
                    mask: self.player_data_changes.clone(),
                    values: self.data,
                    quest_log: self.quest_log_rows_for_update_like_cpp(),
                }),
            active_player_data: (include_active_player
                && self.active_player_data_changes.is_any_set())
            .then(|| ActivePlayerDataUpdate {
                mask: self.active_player_data_changes.clone(),
                values: self.active_data.clone(),
                local_flags: self.gameplay_state.active_local_flags,
                transport_server_time: self.gameplay_state.active_transport_server_time,
                rest_info_change_masks: self.rest_info_change_masks,
            }),
            derived_stats: self.derived_stats_values_update(include_active_player),
        }
    }
}
