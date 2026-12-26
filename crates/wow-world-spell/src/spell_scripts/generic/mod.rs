// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations ported from TrinityCore
//! 3.4.3 `spell_generic.cpp` (`172` exact `ScriptName` registrations across
//! shards A, B, and C).

mod generic_a1;
mod generic_a2;
mod generic_a3;
mod generic_a4;
mod generic_b1;
mod generic_b2;
mod generic_b3;
mod generic_c1;
mod generic_c2;
mod generic_c3;

use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

#[cfg(test)]
pub(crate) use generic_a1::{SCRIPT_NAMES_A, register_a};
#[cfg(test)]
pub(crate) use generic_b1::{SCRIPT_NAMES_B, register_b};
#[cfg(test)]
pub(crate) use generic_c1::{SCRIPT_NAMES_C, register_c};

/// Register all `172` generic `SpellScript` / `AuraScript` bindings from
/// `AddSC_generic_spell_scripts()`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    generic_a1::register_a(reg);
    generic_b1::register_b(reg);
    generic_c1::register_c(reg);
}
