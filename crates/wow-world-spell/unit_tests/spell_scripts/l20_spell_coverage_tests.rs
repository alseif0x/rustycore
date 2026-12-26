// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Final `L20` (`P2.256`) exact-set coverage assertions for all `974`
//! first-party C++ `SpellScript` + `AuraScript` bindings across:
//! - Track B1 `scripts/Spells/` (`14` files): `753` scripts
//! - Track B2 `scripts/Events/` (`12` files): `74` scripts
//! - Track B3 `zone_*.cpp` (`41` active files across EK, Kalimdor, Outland,
//!   Northrend): `147` scripts

use std::collections::HashSet;

use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::{
    classes, events, generic, global_spell_script_registry_like_cpp,
    has_registered_aura_script_like_cpp, has_registered_spell_script_like_cpp, item, pet, quest,
    zones,
};

fn collect_all_l20_spell_script_names() -> Vec<&'static str> {
    let mut names = classes::all_registered_script_names_like_cpp();
    names.extend_from_slice(quest::SCRIPT_NAMES);
    names.extend_from_slice(pet::SCRIPT_NAMES);
    names.extend_from_slice(generic::SCRIPT_NAMES_A);
    names.extend_from_slice(generic::SCRIPT_NAMES_B);
    names.extend_from_slice(generic::SCRIPT_NAMES_C);
    names.extend_from_slice(item::SCRIPT_NAMES_A);
    names.extend_from_slice(item::SCRIPT_NAMES_B);
    names.extend_from_slice(item::SCRIPT_NAMES_C);
    names.extend_from_slice(item::SCRIPT_NAMES_D);
    names.extend_from_slice(events::SCRIPT_NAMES_A);
    names.extend_from_slice(events::SCRIPT_NAMES_B);
    names.extend_from_slice(zones::SCRIPT_NAMES_A);
    names.extend_from_slice(zones::SCRIPT_NAMES_B);
    names.extend_from_slice(zones::SCRIPT_NAMES_C);
    names.extend_from_slice(zones::SCRIPT_NAMES_D);
    names
}

#[test]
fn l20_registers_exact_974_spell_and_aura_scripts_across_spells_events_and_zones() {
    let names = collect_all_l20_spell_script_names();
    assert_eq!(
        names.len(),
        974,
        "expected 753 Spells + 74 Events + 147 Zones = 974 distinct ScriptNames"
    );

    let mut seen = HashSet::with_capacity(names.len());
    for &name in &names {
        assert!(seen.insert(name), "duplicate L20 spell ScriptName: {name}");
    }

    let reg = global_spell_script_registry_like_cpp();
    assert_eq!(
        reg.len(),
        974,
        "global spell script registry len ({}) must match exact 974 L20 bindings",
        reg.len()
    );
    for &name in &names {
        let Some((_, binding)) = reg.get(name) else {
            panic!("missing L20 spell ScriptName in global registry: {name}");
        };
        assert!(
            binding.has_spell() || binding.has_aura(),
            "registered L20 binding `{name}` has neither spell nor aura handler"
        );
    }
}

#[test]
fn l20_spell_registry_resolves_events_and_zones_bindings_and_fails_closed() {
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (43_883, "spell_brewfest_ram"),
        (61_804, "spell_pilgrims_bounty_feast_on"),
        (83_173, "spell_silverpine_raise_forsaken_83173"),
        (46_444, "spell_arcane_chains_character_force_cast"),
        (56_664, "spell_wintergrasp_force_building"),
        (51_020, "spell_zuldrak_scourge_disguise"),
    ]);

    assert!(has_registered_aura_script_like_cpp(Some(&store), 43_883));
    assert!(has_registered_spell_script_like_cpp(Some(&store), 61_804));
    assert!(has_registered_aura_script_like_cpp(Some(&store), 83_173));
    assert!(has_registered_spell_script_like_cpp(Some(&store), 46_444));
    assert!(has_registered_spell_script_like_cpp(Some(&store), 56_664));
    assert!(has_registered_aura_script_like_cpp(Some(&store), 51_020));
    assert!(!has_registered_spell_script_like_cpp(Some(&store), 999_998));
    assert!(!has_registered_aura_script_like_cpp(Some(&store), 999_998));
}
