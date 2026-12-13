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
    #[cfg(test)]
    pub(in crate::session) fn represented_player_flags_for_rest_state_save_like_cpp(&self) -> u32 {
        self.resolved_player_flags_for_rest_state_save_like_cpp()
            .unwrap_or_else(|| {
                self.lifecycle
                    .represented_loaded_player_flags_for_test_like_cpp()
                    .unwrap_or(0)
            })
    }
    #[cfg(test)]
    pub(in crate::session) async fn process_pending_periodic_player_save_like_cpp(&mut self) {
        crate::handlers::test_support::session_helpers::process_periodic_save(self).await;
    }
    #[cfg(test)]
    pub(in crate::session) fn fixture_mark_player_skills_saved_like_cpp(&mut self) {
        let Some(mut records) =
            crate::session::hub_ref(self).resolved_player_skill_records_like_cpp()
        else {
            return;
        };
        let Some(mut tombstones) =
            crate::session::hub_ref(self).resolved_player_skill_non_durable_tombstones_like_cpp()
        else {
            return;
        };
        for skill in records.values_mut() {
            if skill.state == RepresentedPlayerSkillStateLikeCpp::Deleted {
                tombstones.insert(skill.skill_id);
            }
            skill.state = RepresentedPlayerSkillStateLikeCpp::Unchanged;
        }
        let occupied =
            crate::session::hub_ref(self).complete_player_skill_occupied_slots_like_cpp();
        let _ = crate::handlers::test_support::session_shim_helpers_11::replace_player_skill_runtime_exact_like_cpp(self, records,
            true,
            occupied.is_some(),
            occupied,
            tombstones,);
        self.sync_player_registry_state_like_cpp();
    }
}
