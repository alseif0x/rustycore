// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Synchronous `GameEventMgr` core (`domain-runtime`, no Tokio or SQL).
//!
//! Owns the C++ `GameEventMgr` catalog types, sizing/indexing math, active event
//! set, condition progress/check rules, periodic timing/next-check evaluation,
//! and active quest/vendor caches. Async scheduling, DB persistence, and live
//! map/session fanout remain in `world-server`.

mod announcement;
mod catalog;
mod holidays;
mod manager;
mod registries;
#[cfg(test)]
mod tests;

/// Minutes-to-seconds conversion used by `GameEventMgr` timing formulas.
pub const GAME_EVENT_MINUTE_SECS_LIKE_CPP: u64 = 60;
/// C++ `#define max_ge_check_delay DAY` in `GameEventMgr.h:31`.
pub const MAX_GAME_EVENT_CHECK_DELAY_SECS_LIKE_CPP: u64 = 24 * 60 * 60;

pub use announcement::*;
pub use catalog::*;
pub use holidays::*;
pub use manager::GameEventMgrLikeCpp;
pub use registries::*;
