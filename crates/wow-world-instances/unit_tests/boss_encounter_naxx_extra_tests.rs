// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.61 Naxxramas (15/15 completion) boss encounter scripts.

use wow_core::ObjectGuid;
use wow_entities::{GameObject, MapObjectRecord};
use wow_map::Map;

use crate::boss_encounters::{BossEncounterActionLikeCpp, RaidDifficultyLikeCpp};
use crate::boss_encounters_naxx_extra::*;
use crate::instance_blueprints::{
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, instance_script_register_for_map_like_cpp,
};
use crate::instance_script::{
    EncounterStateLikeCpp, instance_script_clear_like_cpp,
    instance_script_register_door_on_map_like_cpp, instance_script_set_boss_state_on_map_like_cpp,
};

fn has_spell(actions: &[BossEncounterActionLikeCpp], id: u32) -> bool {
    actions.iter().any(
        |a| matches!(a, BossEncounterActionLikeCpp::CastSpell { spell_id, .. } if *spell_id == id),
    )
}

fn has_done(actions: &[BossEncounterActionLikeCpp]) -> bool {
    actions.iter().any(|a| {
        matches!(
            a,
            BossEncounterActionLikeCpp::SetInstanceBossState {
                state: EncounterStateLikeCpp::Done,
                ..
            }
        )
    })
}

#[test]
fn naxx_arachnid_and_plague_remaining_bosses_match_cpp() {
    // 1. Anub'Rekhan (25-man): Locust Swarm25 at 80s + Crypt Guard; Corpse Scarabs on mob/player.
    let mut anub = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_ANUBREKHAN_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = anub.on_engage_like_cpp();
    let swarm = anub.tick_like_cpp(80_000, 70);
    assert!(has_spell(&swarm, SPELL_ANUB_LOCUST_SWARM_25_LIKE_CPP));
    assert!(swarm.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::SummonCreature { entry, count }
            if *entry == NPC_CRYPT_GUARD_LIKE_CPP && *count == 1
    )));
    assert!(has_spell(
        &anub.on_anubrekhan_corpse_scarabs_like_cpp(true),
        SPELL_ANUB_SCARABS_PLAYER_LIKE_CPP
    ));
    assert!(has_spell(
        &anub.on_anubrekhan_corpse_scarabs_like_cpp(false),
        SPELL_ANUB_SCARABS_MOB_LIKE_CPP
    ));

    // 2. Faerlina: Frenzy at 60s; Widow's Embrace dispels frenzy, delays poison volley, flags achievement.
    let mut faer = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_FAERLINA_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = faer.on_engage_like_cpp();
    assert!(faer.is_faerlina_no_embrace_like_cpp());
    assert!(has_spell(
        &faer.tick_like_cpp(60_000, 50),
        SPELL_FAERLINA_FRENZY_LIKE_CPP
    ));
    assert!(has_spell(
        &faer.on_faerlina_widows_embrace_like_cpp(),
        SPELL_FAERLINA_WIDOWS_EMBRACE_10_LIKE_CPP
    ));
    assert!(!faer.is_faerlina_no_embrace_like_cpp());
    assert!(!has_spell(
        &faer.tick_like_cpp(20_000, 40),
        SPELL_FAERLINA_POISON_BOLT_VOLLEY_LIKE_CPP
    ));

    // 3. Maexxna (25-man): Web Spray25 + 8 spiderlings + 30% Frenzy25 (once).
    let mut maex = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_MAEXXNA_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = maex.on_engage_like_cpp();
    assert!(has_spell(
        &maex.tick_like_cpp(40_000, 60),
        SPELL_MAEXXNA_WEB_SPRAY_25_LIKE_CPP
    ));
    assert!(has_spell(
        &maex.tick_like_cpp(1_000, 29),
        SPELL_MAEXXNA_FRENZY_25_LIKE_CPP
    ));
    assert!(!has_spell(
        &maex.tick_like_cpp(1_000, 20),
        SPELL_MAEXXNA_FRENZY_25_LIKE_CPP
    ));

    // 4. Noth: 3 room/balcony cycles -> Berserk on 3rd return.
    let mut noth = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_NOTH_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = noth.on_engage_like_cpp();
    for cycle in 1..=3 {
        let up = noth.tick_like_cpp(110_000, 80 - cycle * 15);
        assert!(has_spell(&up, SPELL_NOTH_TELEPORT_LIKE_CPP));
        assert_eq!(noth.phase, 2);
        let back = noth.tick_like_cpp(70_000, 80 - cycle * 15);
        assert!(has_spell(&back, SPELL_NOTH_TELEPORT_BACK_LIKE_CPP));
        assert_eq!(noth.phase, 1);
        assert_eq!(has_spell(&back, SPELL_NAXX_BERSERK_LIKE_CPP), cycle == 3);
    }
}

#[test]
fn naxx_military_construct_remaining_bosses_and_doors_match_cpp() {
    // 5. Razuvious: Unbalancing Strike + Hopeless on death.
    let mut razu = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_RAZUVIOUS_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = razu.on_engage_like_cpp();
    assert!(has_spell(
        &razu.tick_like_cpp(30_000, 50),
        SPELL_RAZUVIOUS_UNBALANCING_STRIKE_LIKE_CPP
    ));
    let death = razu.on_death_like_cpp();
    assert!(has_spell(&death, SPELL_RAZUVIOUS_HOPELESS_LIKE_CPP));
    assert!(has_done(&death));

    // 6. Gothik: balcony -> 270s descend (live) -> 20s dead teleport -> <=30% opens gate & stops teleport.
    let mut goth = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_GOTHIK_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = goth.on_engage_like_cpp();
    assert!(has_spell(
        &goth.tick_like_cpp(270_000, 100),
        SPELL_GOTHIK_TELEPORT_LIVE_LIKE_CPP
    ));
    assert_eq!(goth.phase, 2);
    assert!(has_spell(
        &goth.tick_like_cpp(20_000, 80),
        SPELL_GOTHIK_TELEPORT_DEAD_LIKE_CPP
    ));
    assert!(!goth.is_gothik_gate_open_like_cpp());
    let low = goth.tick_like_cpp(20_000, 29);
    assert!(goth.is_gothik_gate_open_like_cpp());
    assert!(!has_spell(&low, SPELL_GOTHIK_TELEPORT_LIVE_LIKE_CPP));

    // 7. Grobbulus: Mutating Injection at 20s + Fallout Slime on spray hit.
    let mut grob = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_GROBBULUS_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = grob.on_engage_like_cpp();
    assert!(has_spell(
        &grob.tick_like_cpp(20_000, 75),
        SPELL_GROBBULUS_MUTATING_INJECTION_LIKE_CPP
    ));
    assert!(has_spell(
        &grob.on_grobbulus_slime_spray_hit_like_cpp(),
        SPELL_GROBBULUS_FALLOUT_SLIME_LIKE_CPP
    ));

    // 8. Gluth (25-man): Decimate25 at 105s + Zombie Chow 25m spawn.
    let mut gluth = WotlkNaxxExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_GLUTH_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = gluth.on_engage_like_cpp();
    let dec = gluth.tick_like_cpp(105_000, 50);
    assert!(has_spell(&dec, SPELL_GLUTH_DECIMATE_25_LIKE_CPP));
    assert!(dec.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::SummonCreature { entry, count }
            if *entry == NPC_ZOMBIE_CHOW_25_LIKE_CPP && *count == 2
    )));

    // Live Map door sync for Anub (181195), Noth (181201), Gluth (181120), Razuvious (181124), Gothik (181125).
    let map_id = INSTANCE_MAP_NAXXRAMAS_LIKE_CPP;
    let inst_id = 53_361;
    instance_script_clear_like_cpp(map_id, inst_id);
    assert!(instance_script_register_for_map_like_cpp(map_id, inst_id));
    let mut map = Map::new(u32::from(map_id), inst_id, Default::default(), 300_000);
    for (idx, (entry, boss_id)) in [
        (GO_NAXX_ANUB_DOOR_LIKE_CPP, BOSS_ID_ANUBREKHAN_LIKE_CPP),
        (GO_NAXX_NOTH_EXIT_DOOR_LIKE_CPP, BOSS_ID_NOTH_LIKE_CPP),
        (GO_NAXX_GLUTH_EXIT_DOOR_LIKE_CPP, BOSS_ID_GLUTH_LIKE_CPP),
        (GO_NAXX_RAZUVIOUS_DOOR_LIKE_CPP, BOSS_ID_RAZUVIOUS_LIKE_CPP),
        (GO_NAXX_GOTHIK_EXIT_DOOR_LIKE_CPP, BOSS_ID_GOTHIK_LIKE_CPP),
    ]
    .into_iter()
    .enumerate()
    {
        let guid = ObjectGuid::create_gameobject_like_cpp(1, map_id, entry, (idx + 1) as i64);
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(guid);
        go.world_mut().set_map(u32::from(map_id), inst_id).unwrap();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
        assert_eq!(
            instance_script_register_door_on_map_like_cpp(&mut map, map_id, inst_id, entry, guid),
            Some(false)
        );
        let (outcome, updated) = instance_script_set_boss_state_on_map_like_cpp(
            &mut map,
            map_id,
            inst_id,
            boss_id,
            EncounterStateLikeCpp::Done,
        )
        .unwrap();
        // Gothik (`11`) also shares entrance door `181124` with Razuvious (`NotInProg`).
        let expected_updated = if boss_id == BOSS_ID_GOTHIK_LIKE_CPP {
            2
        } else {
            1
        };
        assert_eq!(updated, expected_updated);
        assert!(
            outcome
                .door_states
                .iter()
                .any(|&(e, open)| e == entry && open)
        );
    }
    instance_script_clear_like_cpp(map_id, inst_id);
}
