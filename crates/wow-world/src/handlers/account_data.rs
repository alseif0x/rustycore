// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Account-data and client-state packet handlers.
//!
//! The account-data handlers, their registration, and their unit tests live
//! in `wow-world-lifecycle` (#1263 F5; #1441 T3a).

mod client_state;

#[cfg(test)]
#[path = "../../unit_tests/handlers/account_data/tests/mod.rs"]
mod tests;
