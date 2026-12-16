// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for concrete WotLK 3.4.3 raid boss encounter scripts (Wave P2.42 / #48).

use wow_core::ObjectGuid;
use wow_entities::{GameObject, MapObjectRecord};
use wow_map::Map;

use crate::boss_encounters::*;
use crate::instance_blueprints::{
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, create_wotlk_instance_script_like_cpp,
};
use crate::instance_script::{
    instance_script_clear_like_cpp, instance_script_register_door_on_map_like_cpp,
    instance_script_register_like_cpp,
};

#[test]
fn patchwerk_hateful_frenzy_berserk_and_live_naxxramas_door_open_match_cpp() {
    let inst_id = 42_001;
    let script =
        create_wotlk_instance_script_like_cpp(INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, inst_id).unwrap();
    instance_script_register_like_cpp(script);

    let mut map = Map::new(
        u32::from(INSTANCE_MAP_NAXXRAMAS_LIKE_CPP),
        inst_id,
        Default::default(),
        300_000,
    );
    // Door 181123 opens when BOSS_PATCHWERK (6) becomes Done.
    let door_guid = ObjectGuid::create_gameobject_like_cpp(1, 533, 181_123, 5001);
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(door_guid);
    go.world_mut().set_map(533, inst_id).unwrap();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut map,
            INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
            inst_id,
            181_123,
            door_guid,
        ),
        Some(false)
    );

    let mut boss = WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_PATCHWERK_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let engage = boss.on_engage_like_cpp();
    apply_boss_encounter_actions_to_map_like_cpp(&mut map, &engage);
    // At 3.6s -> 25-man Hateful Strike (59192).
    let t1 = boss.tick_like_cpp(3_600, 95);
    assert!(t1.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_PATCHWERK_HATEFUL_STRIKE_25_LIKE_CPP,
        target: BossSpellTargetLikeCpp::OffTankHatefulStrike,
        triggered: true,
    }));
    // At <= 5% HP -> Frenzy (28131).
    let t2 = boss.tick_like_cpp(500, 4);
    assert!(t2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_PATCHWERK_FRENZY_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    // Death -> Done -> Naxxramas door 181123 opens live on map (GoState::Active == 0)!
    let death = boss.on_death_like_cpp();
    let applied = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &death);
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].1, 1);
    assert_eq!(map.get_typed_game_object(door_guid).unwrap().data().state, 0);

    instance_script_clear_like_cpp(INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, inst_id);
}

#[test]
fn lich_king_heroic_phases_transitions_and_fury_of_frostmourne_match_cpp() {
    let mut lk = WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_THE_LICH_KING_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = lk.on_engage_like_cpp();

    // Phase 1 Heroic: Shadow Trap (73539) at 15.5s & Heroic 25 Necrotic Plague (73914) at 30s.
    let p1_a = lk.tick_like_cpp(15_500, 90);
    assert!(p1_a.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_SHADOW_TRAP_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let p1_b = lk.tick_like_cpp(14_500, 80);
    assert!(p1_b.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_NECROTIC_PLAGUE_25H_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));

    // Drop to 70% HP -> Transition 1 (Remorseless Winter 68981).
    let t1 = lk.tick_like_cpp(1_000, 70);
    assert_eq!(lk.phase, 2);
    assert!(t1.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_REMORSELESS_WINTER_1_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // 62s later -> Quake (72262) -> enters Phase 2 (internal phase 3).
    let q1 = lk.tick_like_cpp(62_000, 68);
    assert_eq!(lk.phase, 3);
    assert!(q1.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_QUAKE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // 38s in Phase 2 -> Defile (72762) and Val'kyr (69037).
    let p2 = lk.tick_like_cpp(38_000, 55);
    assert!(p2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_DEFILE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));

    // Drop to 40% -> Transition 2 -> 62s -> Phase 3 -> 14s Heroic Harvest Souls (73654).
    let _ = lk.tick_like_cpp(1_000, 40);
    assert_eq!(lk.phase, 4);
    let _ = lk.tick_like_cpp(62_000, 38);
    assert_eq!(lk.phase, 5);
    let p3 = lk.tick_like_cpp(14_000, 25);
    assert!(p3.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_HARVEST_SOULS_HEROIC_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));

    // Drop to 10% -> Outro Fury of Frostmourne (72350).
    let outro = lk.tick_like_cpp(500, 10);
    assert_eq!(lk.phase, 6);
    assert!(outro.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_LK_FURY_OF_FROSTMOURNE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
}

#[test]
fn marrowgar_kelthuzad_and_sartharion_phase_mechanics_match_cpp() {
    // Lord Marrowgar 25-man: Bone Storm lasts 30s (vs 20s on 10-man).
    let mut marrowgar = WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_LORD_MARROWGAR_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = marrowgar.on_engage_like_cpp();
    let storm = marrowgar.tick_like_cpp(45_000, 85);
    assert_eq!(marrowgar.phase, 2);
    assert!(storm.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_MARROWGAR_BONE_STORM_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));
    let _ = marrowgar.tick_like_cpp(20_000, 75);
    assert_eq!(marrowgar.phase, 2); // still spinning at 20s in 25-man!
    let _ = marrowgar.tick_like_cpp(10_000, 70);
    assert_eq!(marrowgar.phase, 1); // ends at 30s!

    // Kel'Thuzad 25-man: Phase 1 -> Phase 2 at 228s -> 4 Guardians at 45% HP.
    let mut kt = WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_KEL_THUZAD_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = kt.on_engage_like_cpp();
    let _ = kt.tick_like_cpp(228_000, 100);
    assert_eq!(kt.phase, 2);
    let p3 = kt.tick_like_cpp(1_000, 44);
    assert!(p3.contains(&BossEncounterActionLikeCpp::SummonCreature {
        entry: NPC_KT_GUARDIAN_OF_ICECROWN_LIKE_CPP,
        count: 4,
    }));

    // Sartharion 3-drake: calls Tenebron (30s), Shadron (75s), Vesperon (120s), Berserks at 10%.
    let mut sarth = WotlkBossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_SARTHARION_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = sarth.on_engage_like_cpp();
    let d1 = sarth.tick_like_cpp(30_000, 90);
    assert!(d1.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_POWER_OF_TENEBRON_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let d2 = sarth.tick_like_cpp(45_000, 70);
    assert!(d2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_POWER_OF_SHADRON_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let d3 = sarth.tick_like_cpp(45_000, 10);
    assert!(d3.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_POWER_OF_VESPERON_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    assert!(d3.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_SARTHARION_BERSERK_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
}
