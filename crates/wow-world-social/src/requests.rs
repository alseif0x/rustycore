use crate::SessionSocialLimits;
#[cfg(test)]
use crate::{RepresentedCalendarAddEventLikeCpp, RepresentedCalendarCommunityInviteLikeCpp};
use wow_world_core::session::{HubMut, HubRef};

impl SessionSocialLimits {
    #[cfg(test)]
    pub(crate) fn represented_calendar_community_invites_like_cpp(
        &self,
    ) -> &[RepresentedCalendarCommunityInviteLikeCpp] {
        &self
            .calendar_test_fixture_like_cpp
            .represented_calendar_community_invites_like_cpp
    }

    #[cfg(test)]
    pub(crate) fn represented_calendar_add_events_like_cpp(
        &self,
    ) -> &[RepresentedCalendarAddEventLikeCpp] {
        &self
            .calendar_test_fixture_like_cpp
            .represented_calendar_add_events_like_cpp
    }

    #[cfg_attr(not(test), allow(unused_variables))]
    pub fn set_represented_arena_team_id_invited_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        arena_team_id: u32,
    ) -> bool {
        let canonical = hub
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.set_arena_team_id_invited_like_cpp(arena_team_id)
            })
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if !canonical && hub.core.player_handle_like_cpp.is_none() {
            return hub
                .mutate_player_battleground_state_like_cpp(|state| {
                    state.set_arena_team_id_invited_like_cpp(arena_team_id);
                })
                .is_some();
        }
        canonical
    }

    pub fn represented_arena_team_id_invited_like_cpp(&self, hub: HubRef<'_>) -> u32 {
        if let Some(invited_id) = hub.core.with_owned_player_like_cpp(|player| {
            player
                .battleground_state_like_cpp()
                .arena_team_id_invited_like_cpp()
        }) {
            return invited_id;
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        if let Some(state) = hub.player_battleground_state_snapshot_like_cpp() {
            return state.arena_team_id_invited_like_cpp();
        }
        0
    }
}
