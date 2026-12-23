// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical SmartAI runtime engine (`SmartScriptMgr` + `SmartScript`, Part-2 Wave P2.2a / #48).

mod action_output;
mod actions;
mod callbacks;
mod conditions;
mod engine;
mod types;

pub use action_output::*;
pub use engine::*;
pub use types::*;

#[cfg(test)]
mod tests;
