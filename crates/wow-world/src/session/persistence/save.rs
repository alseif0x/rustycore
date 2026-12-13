//! Represented Session-side save operations.
//!
//! Moved out of the Session root under #609. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

impl WorldSession {
    pub fn set_player_save_interval_ms_like_cpp(&mut self, interval_ms: u32) {
        self.lifecycle
            .set_player_save_interval_ms_like_cpp(interval_ms);
    }
    pub(in crate::session) fn resolved_player_flags_for_rest_state_save_like_cpp(
        &self,
    ) -> Option<u32> {
        wow_world_quest::QuestRewardCx::resolved_player_flags_for_rest_state_save_from_access_like_cpp(
            &self
                .core
                .xp_gain_access_like_cpp(&self.catalogs, &self.config),
            &self.lifecycle,
            cfg!(test),
            #[cfg(any(test, feature = "test-fixtures"))]
            &self.fixtures.progression.rest_mgr_test_fixture_like_cpp,
        )
    }
}
