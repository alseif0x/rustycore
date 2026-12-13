// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character equipment aggregation and effective stat publication.
//!
//! This module owns the application-side projection from equipped item data and
//! Player-owned item modifiers into the pure `wow-data` stat calculation. The
//! resulting snapshot is published to the canonical Player; packet formatting
//! remains in the character handler adapters.

use super::*;
#[cfg(test)]
pub(crate) use crate::session::hub_support::RepresentedPlayerGearStatsLikeCpp;

impl WorldSession {
    pub(in crate::handlers) fn stats_application_cx_like_cpp(
        &mut self,
    ) -> wow_world_inventory::CharacterStatsApplicationCxLikeCpp<'_> {
        let (inventory, hub) = crate::session::split_inventory_mut(self);
        wow_world_inventory::stats_application_cx_from_hub_like_cpp(hub, inventory)
    }
}
