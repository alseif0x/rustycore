// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Handlers for Group/Party opcodes: PartyInvite, PartyInviteResponse, LeaveGroup.

#[cfg(test)]
use tracing::warn;

#[cfg(test)]
use wow_packet::ClientPacket;
#[cfg(test)]
use wow_packet::packets::party::ClearRaidMarker;
#[cfg(test)]
use wow_social::group::{
    AcceptGroupInviteResultLikeCpp, CreateGroupInviteResultLikeCpp, GroupAuthorityErrorLikeCpp,
    GroupInfo, GroupMemberRemovalKindLikeCpp, GroupPersistenceIntentLikeCpp, GroupRegistry,
    MEMBER_FLAG_ASSISTANT_LIKE_CPP, ReadyCheckEventLikeCpp,
};

mod ops_1;
#[cfg(test)]
#[path = "../../unit_tests/handlers/group/ops_2/test_only.rs"]
mod ops_2;
mod state;
#[cfg(test)]
mod test_shims;
#[allow(unused_imports)]
pub use ops_1::*;
#[allow(unused_imports)]
pub use state::*;

// ── canonical group lookup ────────────────────────────────────────────────────

// ── inventory registrations ───────────────────────────────────────────────────

// ── Helpers ───────────────────────────────────────────────────────────────────

// ── Handler implementations ───────────────────────────────────────────────────

#[cfg(test)]
#[path = "../../unit_tests/handlers/group_tests.rs"]
mod tests;
