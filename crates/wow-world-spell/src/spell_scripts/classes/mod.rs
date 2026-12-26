// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Class `SpellScript` + `AuraScript` implementations ported from
//! `src/server/scripts/Spells/spell_*.cpp` (all 10 WotLK classes = `357` exact
//! `ScriptName` registrations):
//! - Wave `P2.246`: Death Knight (`26`), Hunter (`25`), Paladin (`20`),
//!   Warlock (`33`), Warrior (`27`) = `131`
//! - Wave `P2.247`: Druid (`62`), Mage (`44`), Priest (`64`), Rogue (`29`),
//!   Shaman (`27`) = `226`

pub(crate) mod dk;
pub(crate) mod druid;
pub(crate) mod hunter;
pub(crate) mod mage;
pub(crate) mod paladin;
pub(crate) mod priest;
pub(crate) mod rogue;
pub(crate) mod shaman;
pub(crate) mod warlock;
pub(crate) mod warrior;

use super::registry::SpellScriptRegistryLikeCpp;

/// Register every class spell/aura script family into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    dk::register(reg);
    druid::register(reg);
    hunter::register(reg);
    mage::register(reg);
    paladin::register(reg);
    priest::register(reg);
    rogue::register(reg);
    shaman::register(reg);
    warlock::register(reg);
    warrior::register(reg);
}

#[cfg(test)]
pub(crate) fn all_registered_script_names_like_cpp() -> Vec<&'static str> {
    let mut names = Vec::with_capacity(
        dk::SCRIPT_NAMES.len()
            + druid::SCRIPT_NAMES.len()
            + hunter::SCRIPT_NAMES.len()
            + mage::SCRIPT_NAMES.len()
            + paladin::SCRIPT_NAMES.len()
            + priest::SCRIPT_NAMES_A.len()
            + priest::SCRIPT_NAMES_B.len()
            + rogue::SCRIPT_NAMES.len()
            + shaman::SCRIPT_NAMES.len()
            + warlock::SCRIPT_NAMES.len()
            + warrior::SCRIPT_NAMES.len(),
    );
    names.extend_from_slice(dk::SCRIPT_NAMES);
    names.extend_from_slice(druid::SCRIPT_NAMES);
    names.extend_from_slice(hunter::SCRIPT_NAMES);
    names.extend_from_slice(mage::SCRIPT_NAMES);
    names.extend_from_slice(paladin::SCRIPT_NAMES);
    names.extend_from_slice(priest::SCRIPT_NAMES_A);
    names.extend_from_slice(priest::SCRIPT_NAMES_B);
    names.extend_from_slice(rogue::SCRIPT_NAMES);
    names.extend_from_slice(shaman::SCRIPT_NAMES);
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
        assert_eq!(names.len(), 357);
        let reg = global_spell_script_registry_like_cpp();
        for name in names {
            assert!(
                reg.contains(name),
                "missing global spell_script registration: {name}"
            );
        }
    }
}
