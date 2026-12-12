//! Seasonal, daily and weekly represented quest resets.
//!
//! Moved out of the Session root under #605. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

impl WorldSession {
    #[cfg(test)]
    pub(crate) fn seasonal_quest_bucket_like_cpp(
        &self,
        event_id: u16,
    ) -> Option<BTreeMap<u32, u64>> {
        crate::handlers::test_support::sf::quest_gameplay_snap(self)?
            .seasonal_quests_like_cpp()
            .get(&event_id)
            .cloned()
    }
    #[cfg(test)]
    pub(crate) fn set_seasonal_quest_changed_like_cpp_for_test(&mut self, changed: bool) {
        let _ = crate::handlers::test_support::sf::mutate_quest_gameplay(self, |state| {
            state.set_seasonal_quest_changed_like_cpp(changed);
        });
    }
    #[cfg(test)]
    pub(crate) fn seasonal_quest_changed_like_cpp(&self) -> bool {
        crate::handlers::test_support::sf::quest_gameplay_snap(self)
            .expect("test Player quest owner resolves")
            .seasonal_quest_changed_like_cpp()
    }
}

#[cfg(test)]
#[path = "../../../unit_tests/session/quest/reset/test_only.rs"]
mod test_only;
