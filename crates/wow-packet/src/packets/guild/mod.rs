// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild client and server packets anchored in TrinityCore 3.4.3 `GuildPackets.h`/`.cpp`.

mod bank;
mod client;
mod petition;
mod server;

pub use bank::*;
pub use client::*;
pub use petition::*;
pub use server::*;

#[cfg(test)]
mod tests;
