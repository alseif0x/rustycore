// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World-side adapter for the world-state and instance-admission bodies that
//! moved to `wow_world_instances::instance_session` (#1363 slice 11b). Each
//! method delegates to the same-named session operation (or field or split).

use wow_world_core::session::{HubMut, HubRef};
use wow_world_instances::{InstanceSessionHostLikeCpp, InstanceState};

use super::*;

impl InstanceSessionHostLikeCpp for WorldSession {
    fn split_instances_ref(&self) -> (&InstanceState, HubRef<'_>) {
        crate::session::split_instances_ref(self)
    }
    fn split_instances_mut(&mut self) -> (&mut InstanceState, HubMut<'_>) {
        crate::session::split_instances_mut(self)
    }
    fn is_pvp_realm_like_cpp(&self) -> bool {
        self.view.is_pvp_realm_like_cpp
    }
    #[cfg(test)]
    fn mutate_player_rest_state_like_cpp<R>(
        &mut self,
        f: impl FnOnce(&mut wow_entities::PlayerRestState) -> R,
    ) -> Option<R> {
        crate::handlers::test_support::session_shim_helpers_14::mutate_player_rest_state_like_cpp(
            self, f,
        )
    }
    fn send_represented_resting_player_flag_update_like_cpp(&self) -> bool {
        let (state, hub) = crate::session::split_inventory_ref(self);
        state.send_represented_resting_player_flag_update_like_cpp(hub)
    }
    fn represented_inventory_item_counts_like_cpp(&self) -> Option<HashMap<u32, u32>> {
        let (state, hub) = crate::session::split_inventory_ref(self);
        state.represented_inventory_item_counts_like_cpp(hub)
    }
    fn represented_player_meets_condition_like_cpp(
        &self,
        condition: &wow_data::PlayerConditionEntry,
    ) -> bool {
        self.represented_player_condition_context_like_cpp()
            .as_ref()
            .and_then(|context| context.as_context(self))
            .is_some_and(|context| is_player_meeting_condition_like_cpp(condition, &context))
    }
    fn access_requirement_abort_like_cpp(
        &self,
        map_id: u32,
        requested_difficulty: u8,
    ) -> Option<(u32, u8, i32)> {
        wow_world_instances::access_requirement_abort_like_cpp(self, map_id, requested_difficulty)
    }
    fn current_player_is_in_raid_group_like_cpp(&self) -> bool {
        wow_world_instances::current_player_is_in_raid_group_like_cpp(self)
    }
    fn authoritative_group_membership_like_cpp(&self) -> Option<u64> {
        wow_world_instances::authoritative_group_membership_like_cpp(self)
    }
    fn player_loading(&self) -> Option<ObjectGuid> {
        self.lifecycle.player_loading()
    }
    fn ensure_canonical_player_owner_exists_like_cpp(&mut self, key: wow_map::MapKey) -> bool {
        WorldSession::ensure_canonical_player_owner_exists_like_cpp(self, key)
    }
}
