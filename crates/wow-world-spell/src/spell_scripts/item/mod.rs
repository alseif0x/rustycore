// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations ported from TrinityCore
//! 3.4.3 `spell_item.cpp` (`141` exact `ScriptName` registrations across
//! shards A, B, C, and D).

mod item_a1;
mod item_a2;
mod item_a3;
mod item_b1;
mod item_b2;
mod item_c1;
mod item_c2;
mod item_d1;
mod item_d2;
mod item_d3;

use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

#[cfg(test)]
pub(crate) use item_a1::{SCRIPT_NAMES_A, register_a};
#[cfg(test)]
pub(crate) use item_b1::{SCRIPT_NAMES_B, register_b};
#[cfg(test)]
pub(crate) use item_c1::{SCRIPT_NAMES_C, register_c};
#[cfg(test)]
pub(crate) use item_d1::{SCRIPT_NAMES_D, register_d};

/// Register all `141` item `SpellScript` / `AuraScript` bindings from
/// `AddSC_item_spell_scripts()`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    item_a1::register_a(reg);
    item_b1::register_b(reg);
    item_c1::register_c(reg);
    item_d1::register_d(reg);
}
