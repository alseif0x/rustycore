// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Loot sources: the bodies moved to `wow_world_loot_ops` (#1363 slice 5a);
//! the autostore facade stays here.

use super::*;

mod gameobject_authority;
