// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Chat packet handlers — CMSG_CHAT_MESSAGE_*.
//!
//! Say / Yell / Emote messages are broadcast to nearby players on the same map
//! via the shared PlayerRegistry. Whispers are forwarded to the named target if
//! they are online; otherwise echoed back as a "not found" message.
//!
//! Broadcast ranges use C++ `ListenRange.Say`, `ListenRange.TextEmote`, and
//! `ListenRange.Yell` from `World.cpp`.
//!
//! Reference: C++ `Handlers/ChatHandler.cpp`, `Entities/Player/Player.cpp`,
//! and `Server/Packets/ChatPackets.cpp`.
//!
//! Every handler body now lives in `wow-world-social`; this module is mounted
//! only for the test build and keeps the scenario entry points.

use crate::session::mailbox::{SendAddonIfRegisteredLikeCppCommand, SessionCommand};
use wow_constants::UnitState;
use wow_core::ObjectGuid;

use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};

use crate::session::{ChatPolicyCatalogsLikeCpp, WorldSession};

/// Chat constants and emote ids consumed by the chat scenario module; the
/// text-emote body moved to `wow_world_social::text_emote` (#1363 slice 4a).
pub(crate) use wow_world_social::{
    ANIM_MOUNT_SPECIAL_LIKE_CPP, EMOTE_STATE_DANCE_LIKE_CPP, EMOTE_STATE_SIT_LIKE_CPP,
    LANG_ADDON_LIKE_CPP,
};

mod ops_2;
#[allow(unused_imports)]
pub use ops_2::*;

/// Test-only entry points for the moved chat handlers.
mod test_shims;

#[path = "../../unit_tests/handlers/chat/tests/mod.rs"]
mod tests;

// ── Handler implementations ───────────────────────────────────────
