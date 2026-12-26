// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations ported 1:1 from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_priest.cpp`
//! (`AddSC_priest_spell_scripts`, all 64 `ScriptName` registrations: 35 in
//! `priest_a1..3` + 29 in `priest_b1..3`).

mod priest_a1;
mod priest_a2;
mod priest_a3;
mod priest_b1;
mod priest_b2;
mod priest_b3;

#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use priest_a1::{SCRIPT_NAMES_A, register_a};
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use priest_b1::{SCRIPT_NAMES_B, register_b};

use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// Register all 64 Priest spell/aura scripts into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a(reg);
    register_b(reg);
}
