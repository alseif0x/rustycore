// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World scripts (`CreatureScript`, `GameObjectScript`, `AreaTriggerScript`)
//! ported from TrinityCore 3.4.3 `src/server/scripts/Events/*.cpp` (`19` exact
//! `ScriptName` registrations across `childrens_week`, `darkmoon_faire`,
//! `fireworks_show`, `lunar_festival`, and `zalazane_fall`).

mod childrens_week_1;
mod childrens_week_2;
mod holidays_world_1;
mod holidays_world_2;

use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;

#[cfg(test)]
pub(crate) use childrens_week_1::{SCRIPT_NAMES_CW, register_childrens_week};
#[cfg(test)]
pub(crate) use holidays_world_1::{SCRIPT_NAMES_HOLIDAYS, register_holidays_world};

/// Register all `19` non-spell Event world scripts into `reg`.
pub(crate) fn register(reg: &mut WorldScriptRegistryLikeCpp) {
    childrens_week_1::register_childrens_week(reg);
    holidays_world_1::register_holidays_world(reg);
}

#[cfg(test)]
#[path = "../../../unit_tests/events_childrens_week_tests.rs"]
mod childrens_week_tests;

#[cfg(test)]
#[path = "../../../unit_tests/events_holidays_world_tests.rs"]
mod holidays_world_tests;
