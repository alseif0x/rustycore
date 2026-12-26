// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations ported from TrinityCore
//! 3.4.3 `src/server/scripts/Events/*.cpp` (`74` exact `ScriptName`
//! registrations across shards A and B).

mod events_a1;
mod events_a2;
mod events_a3;
mod events_b1;
mod events_b2;
mod events_b3;

use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

#[cfg(test)]
pub(crate) use events_a1::{SCRIPT_NAMES_A, register_a};
#[cfg(test)]
pub(crate) use events_b1::{SCRIPT_NAMES_B, register_b};

/// Register all `74` holiday/world-event `SpellScript` / `AuraScript` bindings.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    events_a1::register_a(reg);
    events_b1::register_b(reg);
}
