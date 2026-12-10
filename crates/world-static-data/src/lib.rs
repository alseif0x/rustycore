// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Static-data startup loaders adapting `wow-persistence` rows into `wow-data`
//! stores without depending on `wow-world` or Tokio (`#1443` S2).

pub mod area;
pub mod catalogs;
pub mod hotfix;
pub mod hotfix_delivery_metadata;
pub mod player;
pub mod skill_world_rules;
pub mod spell;
pub mod static_data_overlay;
pub mod world;
