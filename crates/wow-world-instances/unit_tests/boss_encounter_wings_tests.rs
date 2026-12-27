// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.49 ICC & Ulduar wing boss encounter scripts
//! (`boss_encounters_icc_ulduar.rs`), including live `Map` door integration.

use wow_core::ObjectGuid;
use wow_entities::{GameObject, MapObjectRecord};
use wow_map::Map;

use crate::boss_encounters::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, RaidDifficultyLikeCpp,
    apply_boss_encounter_actions_to_map_like_cpp,
};
use crate::boss_encounters_icc_ulduar::*;
use crate::instance_blueprints::{
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, INSTANCE_MAP_ULDUAR_LIKE_CPP,
    instance_script_register_for_map_like_cpp,
};
use crate::instance_script::{
    EncounterStateLikeCpp, instance_script_clear_like_cpp,
    instance_script_register_door_on_map_like_cpp, instance_script_set_boss_state_on_map_like_cpp,
};

#[test]
fn icc_wing_bosses_drive_phases_heroic_mechanics_and_live_doors() {
    let inst_id = 63190u32;
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
        inst_id
    ));
    let mut map = Map::new(631, inst_id, Default::default(), 300_000);
    // Register Deathbringer Saurfang exit door 201825 (OpenWhenDone) and Putricide door 201372 (OpenWhenNotInProgress).
    let saurfang_door = ObjectGuid::create_gameobject_like_cpp(1, 631, 201_825, 9101);
    let mut go1 = GameObject::new();
    go1.world_mut().object_mut().create(saurfang_door);
    go1.world_mut().set_map(631, inst_id).unwrap();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go1).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut map,
            INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
            inst_id,
            201_825,
            saurfang_door,
        ),
        Some(false)
    );

    // 1. Lady Deathwhisper (25H): Mana Barrier -> break barrier -> P2 Frostbolt Volley + Dominate Mind.
    let mut ldw = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_LADY_DEATHWHISPER_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let ldw_eng = ldw.on_engage_like_cpp();
    assert!(ldw_eng.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LDW_MANA_BARRIER_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let p2 = ldw.break_mana_barrier_like_cpp();
    assert_eq!(ldw.phase, 2);
    assert!(p2.contains(&BossEncounterActionLikeCpp::EnterPhase { phase: 2 }));
    let ldw_tick = ldw.tick_like_cpp(27_000);
    assert!(ldw_tick.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LDW_DOMINATE_MIND_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    assert!(ldw_tick.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LDW_FROSTBOLT_VOLLEY_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // 2. Deathbringer Saurfang: 100 Blood Power -> Mark; 30% HP -> Frenzy; death opens exit door 201825!
    let mut saurfang = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_DEATHBRINGER_SAURFANG_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &saurfang.on_engage_like_cpp());
    assert!(saurfang.add_blood_power_like_cpp(60).is_empty());
    let mark = saurfang.add_blood_power_like_cpp(40);
    assert_eq!(saurfang.resource_or_stacks, 0);
    assert!(mark.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_SAURFANG_MARK_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let frenzy = saurfang.on_health_pct_like_cpp(29);
    assert!(frenzy.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_SAURFANG_FRENZY_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let done =
        apply_boss_encounter_actions_to_map_like_cpp(&mut map, &saurfang.on_death_like_cpp());
    assert_eq!(done[0].1, 1);
    assert_eq!(
        map.get_typed_game_object(saurfang_door)
            .unwrap()
            .data()
            .state,
        0
    );

    // 3. Professor Putricide (25H): Unbound Plague + 80% P2 Tear Gas/Malleable Goo + 35% P3 Mutated Plague.
    let mut putricide = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_PROFESSOR_PUTRICIDE_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = putricide.on_engage_like_cpp();
    let pp_ub = putricide.tick_like_cpp(20_000);
    assert!(pp_ub.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_PUTRICIDE_UNBOUND_PLAGUE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let pp_p2 = putricide.on_health_pct_like_cpp(79);
    assert_eq!(putricide.phase, 2);
    assert!(pp_p2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_PUTRICIDE_TEAR_GAS_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));
    let pp_goo = putricide.tick_like_cpp(25_000);
    assert!(pp_goo.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_PUTRICIDE_MALLEABLE_GOO_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let _ = putricide.on_health_pct_like_cpp(34);
    assert_eq!(putricide.phase, 3);
    let pp_plague = putricide.tick_like_cpp(10_000);
    assert!(pp_plague.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_PUTRICIDE_MUTATED_PLAGUE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::CurrentVictim,
        triggered: false,
    }));

    // 4. Sindragosa: Frost Aura -> Air Phase after 85% -> Phase 3 Mystic Buffet at 35%.
    let mut sindra = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_SINDRAGOSA_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let s_eng = sindra.on_engage_like_cpp();
    assert!(s_eng.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_SINDRAGOSA_FROST_AURA_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let _ = sindra.on_health_pct_like_cpp(84);
    let air = sindra.tick_like_cpp(50_000);
    assert_eq!(sindra.phase, 2);
    assert!(air.contains(&BossEncounterActionLikeCpp::EnterPhase { phase: 2 }));
    let beacon = sindra.tick_like_cpp(7_000);
    assert!(beacon.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_SINDRAGOSA_FROST_BEACON_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let p3 = sindra.on_health_pct_like_cpp(34);
    assert_eq!(sindra.phase, 3);
    assert!(p3.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_SINDRAGOSA_MYSTIC_BUFFET_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));

    instance_script_clear_like_cpp(INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, inst_id);
}

#[test]
fn ulduar_keepers_and_flame_leviathan_unlock_ancient_gate_of_the_keepers() {
    let inst_id = 60390u32;
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_ULDUAR_LIKE_CPP,
        inst_id
    ));
    let mut map = Map::new(603, inst_id, Default::default(), 300_000);
    let ancient_gate = ObjectGuid::create_gameobject_like_cpp(1, 603, 194_255, 9201);
    let mut gate_go = GameObject::new();
    gate_go.world_mut().object_mut().create(ancient_gate);
    gate_go.world_mut().set_map(603, inst_id).unwrap();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(gate_go).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut map,
            INSTANCE_MAP_ULDUAR_LIKE_CPP,
            inst_id,
            194_255,
            ancient_gate,
        ),
        Some(false) // closed until Hodir (7), Thorim (8), Freya (9), Mimiron (10) are all Done!
    );

    // 1. Flame Leviathan (4-Tower Hard Mode + Systems Shutdown).
    let mut fl = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_FLAME_LEVIATHAN_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    fl.set_hard_mode_level_like_cpp(4);
    let fl_eng = fl.on_engage_like_cpp();
    assert!(fl_eng.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_FL_TOWER_OF_LIFE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let shutdown = fl.trigger_systems_shutdown_like_cpp();
    assert!(shutdown.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_FL_SYSTEMS_SHUTDOWN_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));

    // Mark Hodir (7) Done first, then defeat Thorim (8), Freya (9), and Mimiron (10) -> Ancient Gate opens!
    let _ = instance_script_set_boss_state_on_map_like_cpp(
        &mut map,
        INSTANCE_MAP_ULDUAR_LIKE_CPP,
        inst_id,
        7,
        EncounterStateLikeCpp::Done,
    );

    // 2. Thorim (Sif Hard Mode) -> P2 Blizzard + defeat.
    let mut thorim = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_THORIM_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    thorim.set_hard_mode_level_like_cpp(1);
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &thorim.on_engage_like_cpp());
    let _ = thorim.advance_phase_like_cpp();
    assert_eq!(thorim.phase, 2);
    let sif = thorim.tick_like_cpp(18_000);
    assert!(sif.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_THORIM_SIF_BLIZZARD_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &thorim.on_death_like_cpp());

    // 3. Freya (3-Elder Hard Mode): 6 waves deplete 150 stacks -> P2 -> defeat.
    let mut freya = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_FREYA_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    freya.set_hard_mode_level_like_cpp(3);
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &freya.on_engage_like_cpp());
    assert_eq!(freya.resource_or_stacks, 150);
    let _ = freya.tick_like_cpp(10_000);
    for _ in 0..5 {
        let _ = freya.tick_like_cpp(60_000);
    }
    assert_eq!(freya.resource_or_stacks, 0);
    assert_eq!(freya.phase, 2);
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &freya.on_death_like_cpp());
    // Still closed until Mimiron is Done!
    assert_eq!(
        map.get_typed_game_object(ancient_gate)
            .unwrap()
            .data()
            .state,
        1
    );

    // 4. Mimiron (Firefighter Hard Mode): P1 -> P2 -> P3 -> P4 -> defeat opens Ancient Gate 194255!
    let mut mimiron = WotlkWingBossEncounterLikeCpp::for_creature_like_cpp(
        NPC_MIMIRON_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    mimiron.set_hard_mode_level_like_cpp(1);
    let mim_eng = mimiron.on_engage_like_cpp();
    assert!(mim_eng.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_MIMIRON_EMERGENCY_MODE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &mim_eng);
    let _ = mimiron.advance_phase_like_cpp(); // P2
    let _ = mimiron.advance_phase_like_cpp(); // P3
    let _ = mimiron.advance_phase_like_cpp(); // P4
    assert_eq!(mimiron.phase, 4);
    let mim_done =
        apply_boss_encounter_actions_to_map_like_cpp(&mut map, &mimiron.on_death_like_cpp());
    assert_eq!(mim_done[0].1, 1);
    assert_eq!(
        map.get_typed_game_object(ancient_gate)
            .unwrap()
            .data()
            .state,
        0
    ); // OPEN!

    instance_script_clear_like_cpp(INSTANCE_MAP_ULDUAR_LIKE_CPP, inst_id);
}
