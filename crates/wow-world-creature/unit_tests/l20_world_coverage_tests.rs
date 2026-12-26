// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Final `L20` (`P2.256`) exact-set coverage & live dispatch hook tests for all
//! `186` built-in World Scripts owned by `wow-world-creature::world_scripts`
//! (`8` `Spells/*.cpp` `AreaTriggerAI`s + `19` `Events/*.cpp` + `78`
//! EK-Core/Kalimdor/Outland + `81` Silverpine/Northrend; complementing the `7`
//! `zone_wintergrasp.cpp` non-spell scripts in `wow-world-instances` for `193`
//! total non-spell `L20` scripts and `1,167` combined with the `974` spell
//! scripts).

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_world_core::session::{
    WorldScriptEventLikeCpp, dispatch_world_script_hook_like_cpp,
    has_world_script_dispatch_hook_like_cpp,
};

use crate::world_scripts::{
    WorldScriptRegistryLikeCpp, events, global_world_script_registry_like_cpp,
    install_world_script_dispatch_hook_like_cpp, spell_areatriggers, zones,
};

fn collect_all_l20_world_script_names() -> Vec<&'static str> {
    let mut names = Vec::with_capacity(186);
    names.extend_from_slice(spell_areatriggers::SCRIPT_NAMES);
    names.extend_from_slice(events::SCRIPT_NAMES_CW);
    names.extend_from_slice(events::SCRIPT_NAMES_HOLIDAYS);
    names.extend_from_slice(zones::SCRIPT_NAMES_EK_CORE);
    names.extend_from_slice(zones::SCRIPT_NAMES_KALIMDOR);
    names.extend_from_slice(zones::SCRIPT_NAMES_OUTLAND_A);
    names.extend_from_slice(zones::SCRIPT_NAMES_OUTLAND_B);
    names.extend_from_slice(zones::SCRIPT_NAMES_SILVERPINE_A);
    names.extend_from_slice(zones::SCRIPT_NAMES_SILVERPINE_B);
    names.extend_from_slice(zones::SCRIPT_NAMES_NORTHREND_A);
    names.extend_from_slice(zones::SCRIPT_NAMES_NORTHREND_B);
    names
}

fn registry_contains_any(reg: &WorldScriptRegistryLikeCpp, name: &str) -> bool {
    reg.has_creature_script(name)
        || reg.has_gameobject_script(name)
        || reg.has_areatrigger_script(name)
        || reg.has_condition_script(name)
        || reg.has_conversation_script(name)
        || reg.has_achievement_criteria_script(name)
        || reg.has_player_script(name)
}

#[test]
fn l20_registers_exact_186_world_scripts_without_duplicates() {
    let names = collect_all_l20_world_script_names();
    assert_eq!(
        names.len(),
        186,
        "expected 8 Spell ATs + 19 Events + 78 EK/Kal/Outland + 81 Silverpine/Northrend = 186"
    );

    let mut seen = HashSet::with_capacity(names.len());
    for &name in &names {
        assert!(seen.insert(name), "duplicate L20 world ScriptName: {name}");
    }

    let reg = global_world_script_registry_like_cpp();
    let counts = reg.counts();
    assert_eq!(
        counts.total(),
        186,
        "global world script registry total ({}) must equal exact 186 ({counts:?})",
        counts.total()
    );
    assert_eq!(counts.areatriggers, 15);
    assert_eq!(counts.conditions, 1);
    assert_eq!(counts.conversations, 2);
    assert_eq!(counts.players, 1);
    assert!(counts.creatures >= 150 && counts.gameobjects >= 10);

    for &name in &names {
        assert!(
            registry_contains_any(reg, name),
            "missing L20 world ScriptName in global registry: {name}"
        );
    }
    assert!(!registry_contains_any(reg, "nonexistent_world_script_name"));
}

#[test]
fn l20_process_dispatch_hook_installs_and_routes_named_world_scripts() {
    install_world_script_dispatch_hook_like_cpp();
    assert!(has_world_script_dispatch_hook_like_cpp());

    let player = ObjectGuid::create_player(1, 55_001);
    let creature = ObjectGuid::create_creature_like_cpp(0, 530, 18_423, 55_002);

    // ConditionScript `conditition_nagrand_banner` (verbatim C++ spelling) routes through hook.
    let cond_ev = WorldScriptEventLikeCpp::ConditionCheck {
        script_name: "conditition_nagrand_banner".to_owned(),
        source_guid: player,
        target_guid: Some(creature),
        map_id: 530,
        instance_id: 0,
        param0: 0,
        param1: 0,
        param2: 0,
    };
    let cond_out = dispatch_world_script_hook_like_cpp(&cond_ev);
    assert!(
        cond_out.handled,
        "registered condition script must handle event"
    );

    // AreaTriggerScript `at_darkmoon_faire_entrance` routes cleanly through process hook.
    let at_ev = WorldScriptEventLikeCpp::AreaTriggerOnTrigger {
        script_name: "at_darkmoon_faire_entrance".to_owned(),
        trigger_id: 7_733,
        player_guid: player,
        map_id: 0,
        instance_id: 0,
        entered: true,
    };
    let at_out = dispatch_world_script_hook_like_cpp(&at_ev);
    assert!(
        at_out.handled,
        "registered AreaTrigger script must handle event"
    );

    // Unknown ScriptName stays strictly fail-closed.
    let unknown_ev = WorldScriptEventLikeCpp::AreaTriggerOnTrigger {
        script_name: "unregistered_script_xyz".to_owned(),
        trigger_id: 1,
        player_guid: player,
        map_id: 0,
        instance_id: 0,
        entered: true,
    };
    assert!(!dispatch_world_script_hook_like_cpp(&unknown_ev).handled);
}
