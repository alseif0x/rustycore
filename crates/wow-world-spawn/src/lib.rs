// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical spawn store loading, world-state catalog, and loaded-grid
//! creature/gameobject/areatrigger spawn resolvers (`#1443` S3).

pub mod creature_addon_provenance;
pub mod creature_loaded_grid;
pub mod game_event_spawn;
pub mod game_event_unspawn;
pub mod gameobject_loaded_grid;
pub mod loaded_grid_records;
pub mod spawn_store_loader;
pub mod trigger_loaded_grid;
