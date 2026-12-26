// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Class `SpellScript` + `AuraScript` implementations ported from
//! `src/server/scripts/Spells/spell_*.cpp`.
//!
//! Wave `P2.246` (Part A): Death Knight (`26`), Hunter (`25`), Paladin (`20`),
//! Warlock (`33`), Warrior (`27`) = `131` exact `ScriptName` registrations.

pub(crate) mod dk;
pub(crate) mod hunter;
pub(crate) mod paladin;
pub(crate) mod warlock;
pub(crate) mod warrior;

use super::registry::SpellScriptRegistryLikeCpp;

/// Register every class spell/aura script family into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    dk::register(reg);
    hunter::register(reg);
    paladin::register(reg);
    warlock::register(reg);
    warrior::register(reg);
}

#[cfg(test)]
pub(crate) fn all_registered_script_names_like_cpp() -> Vec<&'static str> {
    let mut names = Vec::with_capacity(
        dk::SCRIPT_NAMES.len()
            + hunter::SCRIPT_NAMES.len()
            + paladin::SCRIPT_NAMES.len()
            + warlock::SCRIPT_NAMES.len()
            + warrior::SCRIPT_NAMES.len(),
    );
    names.extend_from_slice(dk::SCRIPT_NAMES);
    names.extend_from_slice(hunter::SCRIPT_NAMES);
    names.extend_from_slice(paladin::SCRIPT_NAMES);
    names.extend_from_slice(warlock::SCRIPT_NAMES);
    names.extend_from_slice(warrior::SCRIPT_NAMES);
    names
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::all_registered_script_names_like_cpp;
    use crate::spell_scripts::global_spell_script_registry_like_cpp;

    #[test]
    fn global_registry_contains_all_class_script_names_without_duplicates() {
        let names = all_registered_script_names_like_cpp();
        let unique: HashSet<&str> = names.iter().copied().collect();
        assert_eq!(names.len(), unique.len(), "duplicate class ScriptName");
        assert_eq!(names.len(), 131);
        let reg = global_spell_script_registry_like_cpp();
        for name in names {
            assert!(
                reg.contains(name),
                "missing global spell_script registration: {name}"
            );
        }
    }
}
