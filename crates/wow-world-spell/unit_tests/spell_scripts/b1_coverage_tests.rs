// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Track B1 (`P2.250`) exact-set coverage assertions for all `14` content files
//! under TrinityCore 3.4.3 `src/server/scripts/Spells/` (`753` distinct
//! `ScriptName`s) and legacy `AfterDispel` backlash double-fire unification.

use std::collections::HashSet;

use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::aura_session::should_run_legacy_dispel_backlash_like_cpp;
use crate::spell_scripts::{
    classes, generic, global_spell_script_registry_like_cpp, has_registered_aura_script_like_cpp,
    has_registered_spell_script_like_cpp, item, pet, quest,
};

fn collect_all_b1_script_names() -> Vec<&'static str> {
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
    names
}

#[test]
fn track_b1_registers_all_753_spells_dir_script_names_without_duplicates() {
    let names = collect_all_b1_script_names();
    assert_eq!(
        names.len(),
        753,
        "357 class + 61 quest + 22 pet + 172 generic + 141 item"
    );

    let mut seen = HashSet::with_capacity(names.len());
    for &name in &names {
        assert!(seen.insert(name), "duplicate Track B1 ScriptName: {name}");
    }

    let reg = global_spell_script_registry_like_cpp();
    assert!(
        reg.len() >= 753,
        "global spell script registry has {} entries, expected >= 753",
        reg.len()
    );
    for &name in &names {
        let Some((_, binding)) = reg.get(name) else {
            panic!("missing Track B1 ScriptName in global registry: {name}");
        };
        assert!(
            binding.has_spell() || binding.has_aura(),
            "registered Track B1 binding `{name}` has neither spell nor aura handler"
        );
    }
}

#[test]
fn track_b1_fail_closed_for_unscripted_and_resolves_bound_families() {
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (49_576, "spell_dk_death_grip_initial"),
        (55, "spell_q55_sacred_cleansing"),
        (34_902, "spell_gen_pet_calculate"),
        (20_577, "spell_gen_cannibalize"),
        (4_071, "spell_item_arcanite_dragonling"),
    ]);

    assert!(has_registered_spell_script_like_cpp(Some(&store), 49_576));
    assert!(has_registered_spell_script_like_cpp(Some(&store), 55));
    assert!(has_registered_aura_script_like_cpp(Some(&store), 34_902));
    assert!(has_registered_spell_script_like_cpp(Some(&store), 20_577));
    assert!(has_registered_spell_script_like_cpp(Some(&store), 4_071));

    // Unscripted spell stays strictly fail-closed.
    assert!(!has_registered_spell_script_like_cpp(Some(&store), 999_999));
    assert!(!has_registered_aura_script_like_cpp(Some(&store), 999_999));
    assert!(!has_registered_spell_script_like_cpp(None, 49_576));
}

#[test]
fn legacy_dispel_backlash_skips_when_after_dispel_script_is_bound() {
    // Synthetic tests with no `spell_script_names` store keep legacy fallback active.
    assert!(should_run_legacy_dispel_backlash_like_cpp(None, 30_108));
    assert!(should_run_legacy_dispel_backlash_like_cpp(None, 34_914));

    // Empty store (unbound spell IDs) also preserves legacy fallback.
    let empty_store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([]);
    assert!(should_run_legacy_dispel_backlash_like_cpp(
        Some(&empty_store),
        30_108
    ));
    assert!(should_run_legacy_dispel_backlash_like_cpp(
        Some(&empty_store),
        34_914
    ));

    // Production DB rows bind `spell_warl_unstable_affliction` and
    // `spell_pri_vampiric_touch` (`AfterDispel` hooks), suppressing duplicate legacy backlash.
    let prod_store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (30_108, "spell_warl_unstable_affliction"),
        (47_843, "spell_warl_unstable_affliction"),
        (34_914, "spell_pri_vampiric_touch"),
        (48_160, "spell_pri_vampiric_touch"),
    ]);
    assert!(!should_run_legacy_dispel_backlash_like_cpp(
        Some(&prod_store),
        30_108
    ));
    assert!(!should_run_legacy_dispel_backlash_like_cpp(
        Some(&prod_store),
        47_843
    ));
    assert!(!should_run_legacy_dispel_backlash_like_cpp(
        Some(&prod_store),
        34_914
    ));
    assert!(!should_run_legacy_dispel_backlash_like_cpp(
        Some(&prod_store),
        48_160
    ));
}
