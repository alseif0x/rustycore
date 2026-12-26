// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations ported from TrinityCore
//! 3.4.3 `src/server/scripts/{EasternKingdoms,Kalimdor,Outland,Northrend}/zone_*.cpp`
//! (`147` exact `ScriptName` registrations across shards A, B, C, and D).

mod zones_a1;
mod zones_a2;
mod zones_a3;
mod zones_b1;
mod zones_b2;
mod zones_b3;
mod zones_c1;
mod zones_c2;
mod zones_c3;
mod zones_d1;
mod zones_d2;
mod zones_d3;

use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

#[cfg(test)]
pub(crate) use zones_a1::{SCRIPT_NAMES_A, register_a};
#[cfg(test)]
pub(crate) use zones_b1::{SCRIPT_NAMES_B, register_b};
#[cfg(test)]
pub(crate) use zones_c1::{SCRIPT_NAMES_C, register_c};
#[cfg(test)]
pub(crate) use zones_d1::{SCRIPT_NAMES_D, register_d};

/// Register all `147` Zone `SpellScript` / `AuraScript` bindings across
/// Eastern Kingdoms, Kalimdor, Outland, and Northrend.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    zones_a1::register_a(reg);
    zones_b1::register_b(reg);
    zones_c1::register_c(reg);
    zones_d1::register_d(reg);
}
