// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Stand state adapter: private Session responsibility.
//! Relocated under #1233; canonical state, phase order and public paths are unchanged.

#[cfg(test)]
use super::TitanGripPenaltyAction;
use super::WorldSession;

#[cfg(test)]
pub(crate) use wow_world_core::session::{
    RepresentedLiveApplicationLikeCpp, RepresentedLiveIntentAppliedLikeCpp,
    RepresentedLiveIntentApplyOutcomeLikeCpp, RepresentedLiveIntentLikeCpp,
    RepresentedStandChannelCancellationBoundary, RepresentedStandStateChangedLikeCpp,
};

impl WorldSession {
    #[cfg(test)]
    pub(crate) fn represented_titan_grip_penalty_actions_like_cpp(
        &self,
    ) -> &[TitanGripPenaltyAction] {
        self.inventory
            .represented_titan_grip_penalty_actions_for_test_like_cpp()
    }
}
