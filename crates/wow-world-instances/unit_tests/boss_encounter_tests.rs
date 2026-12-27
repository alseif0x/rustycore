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
    assert_eq!(
        map.get_typed_game_object(door_guid).unwrap().data().state,
        0
    );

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

#[test]
fn ulduar_xt002_hardmode_yogg_saron_and_algalon_mechanics_match_cpp() {
    use crate::boss_encounters_ulduar_toc::*;

    // XT-002 exposes heart at 75% HP; destroying Heart triggers Heartbreak & Hard Mode adds.
    let mut xt = WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_XT002_DECONSTRUCTOR_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = xt.on_engage_like_cpp();
    let heart = xt.tick_like_cpp(1_000, 74);
    assert_eq!(xt.phase, 2);
    assert!(heart.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_XT_EXPOSED_HEART_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let hm = xt.trigger_xt002_hard_mode_like_cpp();
    assert!(xt.hard_mode);
    assert!(hm.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_XT_HEARTBREAK_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let hm_casts = xt.tick_like_cpp(20_000, 90);
    assert!(hm_casts.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_XT_SUMMON_LIFE_SPARK_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: true,
    }));
    assert!(hm_casts.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_XT_SUMMON_VOID_ZONE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: true,
    }));

    // Yogg-Saron: P1 Sara -> P2 Brain/Tentacles -> P3 <= 30% Lunatic Gaze + 25-man Deafening Roar.
    let mut yogg = WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_YOGG_SARON_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = yogg.on_engage_like_cpp();
    let p2 = yogg.advance_yogg_phase_two_like_cpp();
    assert_eq!(yogg.phase, 2);
    assert!(p2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_YOGG_PHASE_2_TRANSFORM_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let p3 = yogg.tick_like_cpp(1_000, 29);
    assert_eq!(yogg.phase, 3);
    assert!(p3.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_YOGG_PHASE_3_TRANSFORM_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let p3_roar = yogg.tick_like_cpp(30_000, 20);
    assert!(p3_roar.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_YOGG_DEAFENING_ROAR_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // Algalon: Big Bang at 90s, Phase 2 Dark Matter at <= 20% HP, Ascend at 6 min.
    let mut algalon = WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_ALGALON_THE_OBSERVER_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = algalon.on_engage_like_cpp();
    let bb = algalon.tick_like_cpp(90_000, 50);
    assert!(bb.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_ALGALON_BIG_BANG_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));
    let alg_p2 = algalon.tick_like_cpp(1_000, 19);
    assert_eq!(algalon.phase, 2);
    assert!(alg_p2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_ALGALON_DARK_MATTER_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
}

#[test]
fn toc_jaraxxus_anubarak_and_ruby_sanctum_halion_live_door_match_cpp() {
    use crate::boss_encounters_ulduar_toc::*;
    use crate::instance_blueprints_more::INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP;

    // Lord Jaraxxus: Nether Portal at 20s, Infernal Eruption at 80s.
    let mut jaraxxus = WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_LORD_JARAXXUS_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = jaraxxus.on_engage_like_cpp();
    let j1 = jaraxxus.tick_like_cpp(20_000, 85);
    assert!(j1.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_JARAXXUS_NETHER_PORTAL_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));
    let j2 = jaraxxus.tick_like_cpp(60_000, 60);
    assert!(j2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_JARAXXUS_INFERNAL_ERUPTION_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // Anub'arak: Submerges at 80s -> Emerges at +60s -> Leeching Swarm at <= 30% HP.
    let mut anub = WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_ANUBARAK_TRIAL_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = anub.on_engage_like_cpp();
    let sub = anub.tick_like_cpp(80_000, 65);
    assert_eq!(anub.phase, 2);
    assert!(sub.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_ANUB_SUBMERGE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let em = anub.tick_like_cpp(60_000, 65);
    assert_eq!(anub.phase, 1);
    assert!(em.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_ANUB_EMERGE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let swarm = anub.tick_like_cpp(1_000, 29);
    assert_eq!(anub.phase, 3);
    assert!(swarm.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_ANUB_LEECHING_SWARM_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // Halion + live Ruby Sanctum Flame Ring (203007): closes on engage, opens on death, P2@75%, P3@50%.
    let inst_id = 72_443;
    let script =
        create_wotlk_instance_script_like_cpp(INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP, inst_id).unwrap();
    instance_script_register_like_cpp(script);
    let mut map = Map::new(
        u32::from(INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP),
        inst_id,
        Default::default(),
        300_000,
    );
    let ring_guid = ObjectGuid::create_gameobject_like_cpp(1, 724, 203_007, 7001);
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(ring_guid);
    go.world_mut().set_map(724, inst_id).unwrap();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut map,
            INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP,
            inst_id,
            203_007,
            ring_guid,
        ),
        Some(true) // open when Halion is NotStarted
    );

    let mut halion = WotlkTier2BossEncounterLikeCpp::for_creature_entry_like_cpp(
        NPC_HALION_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let engage = halion.on_engage_like_cpp();
    let applied_eng = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &engage);
    assert_eq!(applied_eng[0].1, 1);
    assert_eq!(
        map.get_typed_game_object(ring_guid).unwrap().data().state,
        1
    ); // Ready (closed)

    let h_p2 = halion.tick_like_cpp(1_000, 74);
    assert_eq!(halion.phase, 2);
    assert!(h_p2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_HALION_TWILIGHT_PHASING_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let h_p3 = halion.tick_like_cpp(1_000, 49);
    assert_eq!(halion.phase, 3);
    assert!(h_p3.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_HALION_TWILIGHT_DIVISION_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));

    let death = halion.on_death_like_cpp();
    let applied_death = apply_boss_encounter_actions_to_map_like_cpp(&mut map, &death);
    assert_eq!(applied_death[0].1, 1);
    assert_eq!(
        map.get_typed_game_object(ring_guid).unwrap().data().state,
        0
    ); // Active (open)

    instance_script_clear_like_cpp(INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP, inst_id);
}

#[test]
fn wotlk_five_man_dungeon_bosses_drive_phases_heroic_spells_and_live_doors() {
    use crate::boss_encounters_dungeons::*;
    use crate::instance_blueprints::{
        INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP, instance_script_register_for_map_like_cpp,
    };
    use crate::instance_blueprints_more::INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP;

    // 1. Ingvar (Utgarde Keep 574): Human -> fake death + Annhylde -> Undead -> opens exit door 186756.
    let uk_inst = 57488u32;
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
        uk_inst
    ));
    let mut uk_map = Map::new(
        u32::from(INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP),
        uk_inst,
        Default::default(),
        300_000,
    );
    let uk_door = ObjectGuid::create_gameobject_like_cpp(1, 574, 186_756, 8001);
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(uk_door);
    go.world_mut().set_map(574, uk_inst).unwrap();
    uk_map
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut uk_map,
            INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
            uk_inst,
            186_756,
            uk_door,
        ),
        Some(false) // closed until Ingvar Done
    );

    let mut ingvar =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_INGVAR_LIKE_CPP, true).unwrap();
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut uk_map, &ingvar.on_engage_like_cpp());
    let human_tick = ingvar.tick_like_cpp(2_000);
    assert!(human_tick.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_INGVAR_CLEAVE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::CurrentVictim,
        triggered: false,
    }));
    let p2 = ingvar.on_health_pct_like_cpp(1);
    assert_eq!(ingvar.phase, 2);
    assert!(p2.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_INGVAR_SUMMON_BANSHEE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let resurrect = ingvar.tick_like_cpp(10_000);
    assert_eq!(ingvar.phase, 3);
    assert!(resurrect.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_INGVAR_TRANSFORM_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let undead_tick = ingvar.tick_like_cpp(5_000);
    assert!(
        undead_tick.contains(&BossEncounterActionLikeCpp::CastSpell {
            spell_id: SPELL_INGVAR_DARK_SMASH_LIKE_CPP,
            target: BossSpellTargetLikeCpp::CurrentVictim,
            triggered: false,
        })
    );
    let uk_done =
        apply_boss_encounter_actions_to_map_like_cpp(&mut uk_map, &ingvar.on_death_like_cpp());
    assert_eq!(uk_done[0].1, 1);
    assert_eq!(
        uk_map.get_typed_game_object(uk_door).unwrap().data().state,
        0
    ); // Open!
    instance_script_clear_like_cpp(INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP, uk_inst);

    // 2. King Ymiron (Heroic): 4 boat transitions (80/60/40/20) cast Bjorn -> Torgyn spells.
    let mut ymiron =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_KING_YMIRON_LIKE_CPP, true)
            .unwrap();
    let _ = ymiron.on_engage_like_cpp();
    let _ = ymiron.on_health_pct_like_cpp(80);
    assert_eq!(ymiron.stage_counter, 1);
    let boat1 = ymiron.tick_like_cpp(10_000);
    assert!(boat1.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_YMIRON_BJORN_SPIRIT_FOUNT_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let _ = ymiron.on_health_pct_like_cpp(19);
    assert_eq!(ymiron.stage_counter, 4);

    // 3. Keristrasza (Heroic): requires 3 Containment Spheres before engage, casts Crystallize & Enrage <= 25%.
    let mut keri =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_KERISTRASZA_LIKE_CPP, true)
            .unwrap();
    assert!(keri.on_engage_like_cpp().is_empty());
    assert!(!keri.activate_containment_sphere_like_cpp());
    assert!(!keri.activate_containment_sphere_like_cpp());
    assert!(keri.activate_containment_sphere_like_cpp());
    let k_eng = keri.on_engage_like_cpp();
    assert!(k_eng.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_KERI_INTENSE_COLD_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));
    let k_crys = keri.tick_like_cpp(20_000);
    assert!(k_crys.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_KERI_CRYSTALLIZE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let k_enrage = keri.on_health_pct_like_cpp(24);
    assert!(k_enrage.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_KERI_ENRAGE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: true,
    }));

    // 4. Anub'arak (Azjol-Nerub): Submerges at 75% -> Impale + Guardian -> Emerges after 40s.
    let mut anub =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_ANUBARAK_AZJOL_LIKE_CPP, false)
            .unwrap();
    let _ = anub.on_engage_like_cpp();
    let sub = anub.on_health_pct_like_cpp(74);
    assert_eq!(anub.phase, 2);
    assert!(sub.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_AN_ANUB_SUBMERGE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));
    let impale = anub.tick_like_cpp(4_000);
    assert!(impale.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_AN_ANUB_IMPALE_AURA_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
    let emerge = anub.tick_like_cpp(36_000);
    assert_eq!(anub.phase, 1);
    assert!(emerge.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_AN_ANUB_EMERGE_LIKE_CPP,
        target: BossSpellTargetLikeCpp::SelfUnit,
        triggered: false,
    }));

    // 5. Mal'Ganis (CoS 595, Heroic): surrenders at 1% HP and opens exit gate 191788.
    let cos_inst = 59588u32;
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP,
        cos_inst
    ));
    let mut cos_map = Map::new(595, cos_inst, Default::default(), 300_000);
    let mut mal =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_MALGANIS_LIKE_CPP, true)
            .unwrap();
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut cos_map, &mal.on_engage_like_cpp());
    let m_tick = mal.tick_like_cpp(6_000);
    assert!(m_tick.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_MALGANIS_CARRION_SWARM_H_LIKE_CPP,
        target: BossSpellTargetLikeCpp::CurrentVictim,
        triggered: false,
    }));
    let surrender = mal.on_health_pct_like_cpp(1);
    assert!(mal.defeated);
    let _ = apply_boss_encounter_actions_to_map_like_cpp(&mut cos_map, &surrender);
    instance_script_clear_like_cpp(INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP, cos_inst);

    // 6 & 7. Halls of Reflection: Falric Hopelessness 1/2/3 + Marwyn Shared Suffering.
    let mut falric =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_FALRIC_LIKE_CPP, true).unwrap();
    let _ = falric.on_engage_like_cpp();
    let hope = falric.on_health_pct_like_cpp(10);
    assert_eq!(hope.len(), 3);
    assert_eq!(falric.stage_counter, 3);

    let mut marwyn =
        WotlkDungeonBossEncounterLikeCpp::for_creature_like_cpp(NPC_MARWYN_LIKE_CPP, true).unwrap();
    let _ = marwyn.on_engage_like_cpp();
    let mw = marwyn.tick_like_cpp(15_000);
    assert!(mw.contains(&BossEncounterActionLikeCpp::CastSpell {
        spell_id: SPELL_MARWYN_SHARED_SUFFERING_LIKE_CPP,
        target: BossSpellTargetLikeCpp::RandomPlayer,
        triggered: false,
    }));
}
