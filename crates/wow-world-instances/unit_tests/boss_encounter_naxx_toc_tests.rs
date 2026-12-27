// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.52 concrete Naxxramas wing & Trial of the Crusader boss scripts.

use wow_core::ObjectGuid;
use wow_entities::{GameObject, MapObjectRecord};
use wow_map::Map;

use crate::boss_encounters::{BossEncounterActionLikeCpp, RaidDifficultyLikeCpp};
use crate::boss_encounters_naxx_toc::{
    BOSS_ID_SAPPHIRON_LIKE_CPP, NPC_FACTION_CHAMPIONS_CONTROLLER_LIKE_CPP, NPC_FEUGEN_LIKE_CPP,
    NPC_FOUR_HORSEMEN_BARON_LIKE_CPP, NPC_HEIGAN_LIKE_CPP, NPC_LOATHEB_LIKE_CPP,
    NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP, NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP,
    NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP, NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP,
    NPC_SAPPHIRON_LIKE_CPP, NPC_STALAGG_LIKE_CPP, NPC_THADDIUS_LIKE_CPP,
    NPC_TWIN_VALKYR_FJOLA_LIKE_CPP, SPELL_BEASTS_FURIOUS_CHARGE_LIKE_CPP,
    SPELL_BEASTS_IMPALE_LIKE_CPP, SPELL_BEASTS_JORMUNGAR_ENRAGE_LIKE_CPP,
    SPELL_CHAMPS_HEROISM_LIKE_CPP, SPELL_CHAMPS_PVP_TRINKET_LIKE_CPP,
    SPELL_HEIGAN_PLAGUE_CLOUD_LIKE_CPP, SPELL_HORSEMEN_BARON_MARK_LIKE_CPP,
    SPELL_LOATHEB_INEVITABLE_DOOM_LIKE_CPP, SPELL_LOATHEB_NECROTIC_AURA_LIKE_CPP,
    SPELL_SAPPHIRON_FROST_BREATH_LIKE_CPP, SPELL_SAPPHIRON_ICEBOLT_LIKE_CPP,
    SPELL_THADDIUS_POLARITY_SHIFT_LIKE_CPP, SPELL_VALKYR_DARK_PACT_LIKE_CPP,
    SPELL_VALKYR_LIGHT_VORTEX_LIKE_CPP, WotlkNaxxTocBossEncounterLikeCpp,
};
use crate::instance_blueprints::{
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, instance_script_register_for_map_like_cpp,
};
use crate::instance_script::{
    EncounterStateLikeCpp, instance_script_clear_like_cpp,
    instance_script_register_door_on_map_like_cpp, instance_script_set_boss_state_on_map_like_cpp,
};

fn has_spell(actions: &[BossEncounterActionLikeCpp], spell_id: u32) -> bool {
    actions.iter().any(|a| {
        matches!(
            a,
            BossEncounterActionLikeCpp::CastSpell { spell_id: id, .. } if *id == spell_id
        )
    })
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
fn naxxramas_wing_bosses_and_sapphiron_exit_door_match_cpp() {
    // 1. Heigan: Fight -> 90s Dance (Plague Cloud) -> 45s Fight alternation.
    let mut heigan = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_HEIGAN_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = heigan.on_engage_like_cpp();
    let dance = heigan.tick_like_cpp(90_000, 70);
    assert!(has_spell(&dance, SPELL_HEIGAN_PLAGUE_CLOUD_LIKE_CPP));
    let back_to_fight = heigan.tick_like_cpp(45_000, 70);
    assert!(!has_spell(
        &back_to_fight,
        SPELL_HEIGAN_PLAGUE_CLOUD_LIKE_CPP
    ));

    // 2. Loatheb: Necrotic Aura + Inevitable Doom accelerates to 15s after 5 minutes.
    let mut loatheb = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_LOATHEB_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = loatheb.on_engage_like_cpp();
    let a1 = loatheb.tick_like_cpp(17_000, 90);
    assert!(has_spell(&a1, SPELL_LOATHEB_NECROTIC_AURA_LIKE_CPP));
    let _ = loatheb.tick_like_cpp(283_000, 40); // hits 300s -> Doom accelerated to 15s
    let a2 = loatheb.tick_like_cpp(15_000, 35);
    assert!(has_spell(&a2, SPELL_LOATHEB_INEVITABLE_DOOM_LIKE_CPP));

    // 3. Thaddius: Feugen dies -> >5s revives; both die within 5s -> Phase 2 Polarity Shift!
    let mut thaddius = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_THADDIUS_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = thaddius.on_engage_like_cpp();
    let _ = thaddius.on_thaddius_add_died_like_cpp(NPC_FEUGEN_LIKE_CPP);
    let revived = thaddius.tick_like_cpp(5_000, 100);
    assert!(revived.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::SummonCreature { entry, .. } if *entry == NPC_FEUGEN_LIKE_CPP
    )));
    let _ = thaddius.on_thaddius_add_died_like_cpp(NPC_FEUGEN_LIKE_CPP);
    let _ = thaddius.tick_like_cpp(2_000, 100);
    let p2 = thaddius.on_thaddius_add_died_like_cpp(NPC_STALAGG_LIKE_CPP);
    assert!(!p2.is_empty());
    let shift = thaddius.tick_like_cpp(15_000, 95);
    assert!(has_spell(&shift, SPELL_THADDIUS_POLARITY_SHIFT_LIKE_CPP));

    // 4. Four Horsemen: marks fire, 4 deaths complete encounter.
    let mut horsemen = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_FOUR_HORSEMEN_BARON_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = horsemen.on_engage_like_cpp();
    let marks = horsemen.tick_like_cpp(24_000, 80);
    assert!(has_spell(&marks, SPELL_HORSEMEN_BARON_MARK_LIKE_CPP));
    for _ in 0..3 {
        assert!(horsemen.on_horseman_died_like_cpp().is_empty());
    }
    assert!(has_done(&horsemen.on_horseman_died_like_cpp()));

    // 5. Sapphiron: Air phase casts Icebolts -> Frost Breath -> defeat unlocks door 181225 on live Map!
    let mut sapph = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_SAPPHIRON_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = sapph.on_engage_like_cpp();
    let _ = sapph.tick_like_cpp(45_000, 60); // Take flight (2 icebolts on 10-man)
    assert!(has_spell(
        &sapph.tick_like_cpp(4_000, 60),
        SPELL_SAPPHIRON_ICEBOLT_LIKE_CPP
    ));
    assert!(has_spell(
        &sapph.tick_like_cpp(4_000, 60),
        SPELL_SAPPHIRON_ICEBOLT_LIKE_CPP
    ));
    assert!(has_spell(
        &sapph.tick_like_cpp(4_000, 60),
        SPELL_SAPPHIRON_FROST_BREATH_LIKE_CPP
    ));
    assert!(has_done(&sapph.on_death_like_cpp()));

    let map_id = INSTANCE_MAP_NAXXRAMAS_LIKE_CPP;
    let instance_id = 53_301;
    instance_script_clear_like_cpp(map_id, instance_id);
    assert!(instance_script_register_for_map_like_cpp(
        map_id,
        instance_id
    ));
    let mut map = Map::new(u32::from(map_id), instance_id, Default::default(), 300_000);
    let door_guid = ObjectGuid::create_gameobject_like_cpp(1, map_id, 181_225, 1);
    let mut door = GameObject::new();
    door.world_mut().object_mut().create(door_guid);
    door.world_mut()
        .set_map(u32::from(map_id), instance_id)
        .unwrap();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(door).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut map,
            map_id,
            instance_id,
            181_225,
            door_guid,
        ),
        Some(false)
    );
    let (outcome, updated) = instance_script_set_boss_state_on_map_like_cpp(
        &mut map,
        map_id,
        instance_id,
        BOSS_ID_SAPPHIRON_LIKE_CPP,
        EncounterStateLikeCpp::Done,
    )
    .unwrap();
    assert_eq!(outcome.dungeon_encounter_completed, Some(1119));
    assert_eq!(updated, 1);
    assert!(
        outcome
            .door_states
            .iter()
            .any(|&(go, open)| go == 181_225 && open)
    );
    instance_script_clear_like_cpp(map_id, instance_id);
}

#[test]
fn trial_of_the_crusader_remaining_three_encounters_match_cpp() {
    // 1. Northrend Beasts: Gormok -> Acidmaw/Dreadscale (partner death enrages) -> Icehowl!
    let mut beasts = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = beasts.on_engage_like_cpp();
    assert!(has_spell(
        &beasts.tick_like_cpp(10_000, 80),
        SPELL_BEASTS_IMPALE_LIKE_CPP
    ));
    let stage2 = beasts.on_northrend_beast_died_like_cpp(NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP);
    assert_eq!(stage2.len(), 2); // Summons Acidmaw + Dreadscale
    let enrage = beasts.on_northrend_beast_died_like_cpp(NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP);
    assert!(has_spell(&enrage, SPELL_BEASTS_JORMUNGAR_ENRAGE_LIKE_CPP));
    let stage3 = beasts.on_northrend_beast_died_like_cpp(NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP);
    assert!(stage3.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::SummonCreature { entry, .. }
            if *entry == NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP
    )));
    let crash = beasts.tick_like_cpp(35_000, 75);
    assert!(has_spell(&crash, SPELL_BEASTS_FURIOUS_CHARGE_LIKE_CPP));
    assert!(has_done(&beasts.on_northrend_beast_died_like_cpp(
        NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP
    )));

    // 2. Faction Champions: 6 champions on 10-man, PvP Trinket on CC, Heroism at 35s.
    let mut champs = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_FACTION_CHAMPIONS_CONTROLLER_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = champs.on_engage_like_cpp();
    assert!(has_spell(
        &champs.on_faction_champion_cc_like_cpp(),
        SPELL_CHAMPS_PVP_TRINKET_LIKE_CPP
    ));
    assert!(has_spell(
        &champs.tick_like_cpp(35_000, 60),
        SPELL_CHAMPS_HEROISM_LIKE_CPP
    ));
    for _ in 0..5 {
        assert!(champs.on_faction_champion_died_like_cpp().is_empty());
    }
    assert!(has_done(&champs.on_faction_champion_died_like_cpp()));

    // 3. Twin Val'kyr: Light Vortex at 45s -> Dark Shield + Dark Pact at 90s!
    let mut twins = WotlkNaxxTocBossEncounterLikeCpp::for_npc_entry_like_cpp(
        NPC_TWIN_VALKYR_FJOLA_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic10,
    )
    .unwrap();
    let _ = twins.on_engage_like_cpp();
    assert!(has_spell(
        &twins.tick_like_cpp(45_000, 80),
        SPELL_VALKYR_LIGHT_VORTEX_LIKE_CPP
    ));
    assert!(has_spell(
        &twins.tick_like_cpp(45_000, 65),
        SPELL_VALKYR_DARK_PACT_LIKE_CPP
    ));
    assert!(has_done(&twins.on_death_like_cpp()));
}
