use wow_packet::packets::misc::{CufProfile, MAX_CUF_PROFILES_LIKE_CPP};
use wow_world_core::session::PlayerSaveSessionInputsLikeCpp;
use wow_world_core::session::{
    HubMut, HubRef, PlayerSaveOperationAccessLikeCpp, TOY_FLAG_FAVORITE_LIKE_CPP,
    TOY_FLAG_HAS_FANFARE_LIKE_CPP, player_cuf_profile_from_packet_like_cpp,
};

use super::SessionLifecycleState;
use crate::{AccountHeirloomSaveRowLikeCpp, AccountMountSaveRowLikeCpp, AccountToySaveRowLikeCpp};

impl SessionLifecycleState {
    pub fn player_save_session_inputs_like_cpp(
        &self,
        now_unix_secs: i64,
    ) -> PlayerSaveSessionInputsLikeCpp<'_> {
        PlayerSaveSessionInputsLikeCpp::new_like_cpp(
            now_unix_secs,
            &self.tutorials_changed_like_cpp,
            &self.tutorials_loaded_coherently_like_cpp,
            &self.tutorials_like_cpp,
            &self.tutorials_loaded_from_db_like_cpp,
            &self.login_time,
            &self.total_played_time,
            &self.level_played_time,
        )
    }

    /// None permits normal save preparation; Some is a completed admission decision.
    pub fn defer_player_save_for_transfer_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
    ) -> Option<crate::PlayerSaveOutcomeLikeCpp> {
        let mut owner = hub.core.player_save_operation_access_like_cpp(
            None, None, None, None, None, None, None, None, None,
        );
        self.defer_player_save_for_transfer_with_owner_like_cpp(&mut owner)
    }

    /// Apply the save's transfer and resurrection gates through the selected
    /// canonical Player owner before acquiring fences or capturing a snapshot.
    pub fn defer_player_save_for_transfer_with_owner_like_cpp(
        &mut self,
        owner: &mut PlayerSaveOperationAccessLikeCpp<'_>,
    ) -> Option<crate::PlayerSaveOutcomeLikeCpp> {
        #[cfg(any(test, feature = "test-fixtures"))]
        if owner.owner_handle_absent_like_cpp() {
            return None; // Existing ownerless persistence fixtures, never production.
        }
        match owner.defer_player_save_for_transfer_like_cpp() {
            Some(Some(false)) => None,
            Some(Some(true)) => Some(crate::PlayerSaveOutcomeLikeCpp::Deferred),
            Some(None) => {
                owner.quarantine_like_cpp("deferred player-save revision exhausted");
                Some(crate::PlayerSaveOutcomeLikeCpp::Unavailable)
            }
            None => Some(crate::PlayerSaveOutcomeLikeCpp::Unavailable),
        }
    }

    pub fn set_player_save_interval_ms_like_cpp(&mut self, interval_ms: u32) {
        self.player_save_interval_ms_like_cpp = interval_ms;
        self.reset_player_save_timer_like_cpp();
    }

    pub fn pending_periodic_player_save_like_cpp(&self) -> bool {
        self.pending_periodic_player_save_like_cpp
    }

    /// C++ `Player::GetSaveTimer` (`Player.h:2429`).
    pub fn next_player_save_ms_like_cpp(&self) -> u32 {
        self.next_player_save_ms_like_cpp
    }

    /// C++ `Player::LoadFromDB` (`Player.cpp:17628-17630`):
    /// `m_nextSave = urand(m_nextSave / 2, m_nextSave * 3 / 2);`
    ///
    /// Returns `(0, 0)` when `interval_ms == 0` (autosave disabled). Clamps the
    /// lower bound to `1` for `interval_ms == 1` so a 1 ms interval never
    /// silently disables autosave, and saturates the upper bound at `u32::MAX`.
    pub fn first_player_save_delay_bounds_like_cpp(interval_ms: u32) -> (u32, u32) {
        if interval_ms == 0 {
            return (0, 0);
        }
        let min = (interval_ms / 2).max(1);
        let max = u32::try_from((u64::from(interval_ms) * 3) / 2).unwrap_or(u32::MAX);
        (min, max)
    }

    /// Deterministic core of `randomize_first_player_save_timer_like_cpp`.
    /// Always clears any stale pending flag before arming the new login window.
    pub fn randomize_first_player_save_timer_with_like_cpp(
        &mut self,
        choose_inclusive: impl FnOnce(u32, u32) -> u32,
    ) {
        self.pending_periodic_player_save_like_cpp = false;
        let (min, max) =
            Self::first_player_save_delay_bounds_like_cpp(self.player_save_interval_ms_like_cpp);
        if max == 0 {
            self.next_player_save_ms_like_cpp = 0;
            return;
        }
        self.next_player_save_ms_like_cpp = choose_inclusive(min, max).clamp(min, max);
    }

    /// C++ `Player::LoadFromDB` (`Player.cpp:17628-17630`): randomize the first
    /// periodic save across `[interval / 2, interval * 3 / 2]` to avoid a
    /// synchronized save storm after mass login.
    pub fn randomize_first_player_save_timer_like_cpp(&mut self) {
        use rand::Rng as _;
        self.randomize_first_player_save_timer_with_like_cpp(|min, max| {
            rand::thread_rng().gen_range(min..=max)
        });
    }

    /// C++ `CollectionMgr::SaveAccountHeirlooms`.
    pub fn account_heirloom_save_rows_like_cpp(
        &self,
        hub: HubRef<'_>,
    ) -> Option<Vec<AccountHeirloomSaveRowLikeCpp>> {
        let bnet_account_id = hub.core.battlenet_account_id();
        Some(
            hub.player_collection_state_snapshot_like_cpp()?
                .heirlooms_like_cpp()
                .into_iter()
                .map(|(item_id, data)| AccountHeirloomSaveRowLikeCpp {
                    bnet_account_id,
                    item_id: *item_id,
                    flags: data.flags,
                })
                .collect(),
        )
    }

    /// C++ `CollectionMgr::SaveAccountToys`.
    pub fn account_toy_save_rows_like_cpp(
        &self,
        hub: HubRef<'_>,
    ) -> Option<Vec<AccountToySaveRowLikeCpp>> {
        let bnet_account_id = hub.core.battlenet_account_id();
        Some(
            hub.player_collection_state_snapshot_like_cpp()?
                .toys_like_cpp()
                .into_iter()
                .map(|(item_id, flags)| AccountToySaveRowLikeCpp {
                    bnet_account_id,
                    item_id: *item_id,
                    is_favorite: (*flags & TOY_FLAG_FAVORITE_LIKE_CPP) != 0,
                    has_fanfare: (*flags & TOY_FLAG_HAS_FANFARE_LIKE_CPP) != 0,
                })
                .collect(),
        )
    }

    pub fn reset_player_save_timer_like_cpp(&mut self) {
        self.next_player_save_ms_like_cpp = self.player_save_interval_ms_like_cpp;
        self.pending_periodic_player_save_like_cpp = false;
    }

    pub fn update_player_save_timer_like_cpp(&mut self, diff_ms: u32) {
        if self.player_save_interval_ms_like_cpp == 0 || self.next_player_save_ms_like_cpp == 0 {
            return;
        }

        if diff_ms >= self.next_player_save_ms_like_cpp {
            self.next_player_save_ms_like_cpp = 0;
            self.pending_periodic_player_save_like_cpp = true;
        } else {
            self.next_player_save_ms_like_cpp -= diff_ms;
        }
    }

    /// C++ `CollectionMgr::SaveAccountMounts`.
    pub fn account_mount_save_rows_like_cpp(
        &self,
        hub: HubRef<'_>,
    ) -> Option<Vec<AccountMountSaveRowLikeCpp>> {
        let bnet_account_id = hub.core.battlenet_account_id();
        let mut rows = hub
            .player_collection_state_snapshot_like_cpp()?
            .mounts_like_cpp()
            .into_iter()
            .filter_map(|(spell_id, flags)| {
                Some(AccountMountSaveRowLikeCpp {
                    bnet_account_id,
                    mount_spell_id: u32::try_from(*spell_id).ok()?,
                    flags: *flags,
                })
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|row| row.mount_spell_id);
        Some(rows)
    }

    pub fn represented_save_cuf_profiles_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        profiles: Vec<CufProfile>,
    ) -> bool {
        if profiles.len() > MAX_CUF_PROFILES_LIKE_CPP {
            return false;
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        let fixture_profiles = profiles.clone();
        let profiles = profiles
            .into_iter()
            .map(player_cuf_profile_from_packet_like_cpp)
            .collect::<Vec<_>>();
        let canonical = hub.core.with_owned_player_mut_like_cpp(|player| {
            // C++ `WorldSession::HandleSaveCUFProfiles` saves the sent slots
            // and then empties the rest (MiscHandler.cpp:1115-1119).
            let sent = profiles.len();
            for (slot, profile) in profiles.into_iter().enumerate() {
                player.save_cuf_profile_like_cpp(slot, Some(profile));
            }
            for slot in sent..MAX_CUF_PROFILES_LIKE_CPP {
                player.save_cuf_profile_like_cpp(slot, None);
            }
        });
        if canonical.is_some() {
            return true;
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        if hub.core.player_handle_like_cpp.is_none() {
            hub.fixtures.presentation.cuf_profiles_like_cpp = vec![None; MAX_CUF_PROFILES_LIKE_CPP];
            for (slot, profile) in fixture_profiles.into_iter().enumerate() {
                hub.fixtures.presentation.cuf_profiles_like_cpp[slot] = Some(profile);
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
#[path = "../../unit_tests/periodic_save.rs"]
mod periodic_save_tests;
