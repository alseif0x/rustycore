//! Represented guild membership and its published state.
//!
//! Moved out of the Session root under #615. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

impl WorldSession {
    pub(crate) fn resolved_represented_guild_id_like_cpp(&self) -> Option<u64> {
        wow_world_social::resolved_represented_guild_id_like_cpp(
            &crate::session::hub_ref(self),
            &self.social,
        )
    }
}
