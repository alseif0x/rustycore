//! Represented login, logout, account and shutdown operations.
//!
//! Moved out of the Session root under #632. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;
use wow_world_application::set_loaded_player_identity_like_cpp;

impl WorldSession {
    pub fn set_battlenet_account_id(&mut self, battlenet_account_id: u32) {
        self.core.account_state.battlenet_account_id = battlenet_account_id;
    }
    pub(crate) fn battlenet_account_id(&self) -> u32 {
        self.core.battlenet_account_id()
    }
    pub(crate) fn ensure_login_player_controller_like_cpp(
        &mut self,
        guid: ObjectGuid,
        name: String,
        position: wow_core::Position,
        map_id: u16,
        race: u8,
        class: u8,
        level: u8,
        gender: u8,
    ) -> bool {
        if self.core.player_handle_like_cpp.is_none()
            && !self.player_bootstrap_attached_for_test_like_cpp()
        {
            self.attach_player_controller_like_cpp(SessionPlayerController::new(
                guid, name, position, map_id, race, class, level, gender,
            ));
            true
        } else {
            self.set_player_guid(Some(guid));
            let (state, mut hub) = crate::session::split_lifecycle_mut(self);
            state.set_loaded_player_name_like_cpp(&mut hub, name);
            set_loaded_player_identity_like_cpp(self, map_id, race, class, level, gender);
            crate::session::hub_mut(self).set_player_map_position_like_cpp(map_id, position);
            crate::session::hub_mut(self).set_fall_information_like_cpp(0, position.z);
            false
        }
    }
    pub(in crate::session) fn expand_account_mount_faction_definitions_like_cpp(&mut self) {
        let (state, mut hub) = crate::session::split_lifecycle_mut(self);
        state.expand_account_mount_faction_definitions_like_cpp(&mut hub)
    }
    #[cfg(test)]
    pub(crate) fn account_mounts_like_cpp(&self) -> &HashMap<i32, u8> {
        &self.fixtures.collections.account_mounts_like_cpp
    }
    #[cfg(test)]
    pub(crate) fn represented_at_login_flags_like_cpp(&self) -> u16 {
        wow_world_spell::resolved_represented_at_login_flags_like_cpp(self)
            .expect("test Player persistent-capability owner must resolve")
    }
    pub fn kick(&mut self, reason: &str) {
        self.core.kick(reason)
    }
}

impl crate::session::LifecycleCx<'_> {
    /// C++ `CollectionMgr::CheckHeirloomUpgrades`.
    pub(crate) fn check_account_heirloom_upgrades_like_cpp(
        &mut self,
        item_id: u32,
    ) -> Option<wow_entities::PlayerValuesUpdate> {
        let heirloom_store = Arc::clone(self.hub.catalogs.heirloom_store.as_ref()?);
        let heirloom = heirloom_store.get_by_item_id_like_cpp(item_id)?;
        self.hub
            .shared()
            .player_collection_state_snapshot_like_cpp()?
            .heirlooms_like_cpp()
            .get(&item_id)?;

        let mut heirloom_item_id = u32::try_from(heirloom.static_upgraded_item_id).ok()?;
        let mut new_item_id = 0_u32;
        while let Some(heirloom_diff) = heirloom_store.get_by_item_id_like_cpp(heirloom_item_id) {
            let diff_item_id = u32::try_from(heirloom_diff.item_id).ok()?;
            if self
                .inventory
                .represented_player_has_default_item_entry_like_cpp(self.hub.shared(), diff_item_id)
            {
                new_item_id = diff_item_id;
            }

            let Some(heirloom_sub_item_id) = u32::try_from(heirloom_diff.static_upgraded_item_id)
                .ok()
                .and_then(|static_item_id| {
                    heirloom_store
                        .get_by_item_id_like_cpp(static_item_id)
                        .and_then(|heirloom_sub| u32::try_from(heirloom_sub.item_id).ok())
                })
            else {
                break;
            };
            heirloom_item_id = heirloom_sub_item_id;
        }

        if new_item_id == 0 {
            return None;
        }

        let active_item_id = i32::try_from(item_id).ok()?;
        let active_new_item_id = i32::try_from(new_item_id).ok()?;
        let active_offset = self.hub.core.mutate_canonical_player_like_cpp(|player| {
            player
                .heirlooms_like_cpp()
                .iter()
                .position(|&heirloom_item_id| heirloom_item_id == active_item_id)
        })??;

        let update = self.hub.core.mutate_canonical_player_like_cpp(|player| {
            let set_item = player.set_heirloom_like_cpp(active_offset, active_new_item_id);
            let set_flags = player.set_heirloom_flags_like_cpp(active_offset, 0);
            (set_item && set_flags).then(|| player.values_update(true))
        })??;

        self.hub
            .mutate_player_collection_state_like_cpp(|collections| {
                collections.replace_heirloom_like_cpp(item_id, new_item_id);
            })?;
        Some(update)
    }
}

#[cfg(test)]
#[path = "../../../unit_tests/session/lifecycle_ops/operations/f3_shims.rs"]
mod f3_shims;
