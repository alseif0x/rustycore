// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.55 ICC (12/12 completion), Onyxia, and Malygos boss scripts.

use wow_core::ObjectGuid;
use wow_entities::{GameObject, MapObjectRecord};
use wow_map::Map;

use crate::boss_encounters::{BossEncounterActionLikeCpp, RaidDifficultyLikeCpp};
use crate::boss_encounters_icc_extra::*;
use crate::instance_blueprints::{
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, instance_script_register_for_map_like_cpp,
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
fn icc_remaining_six_bosses_and_valithria_door_match_cpp() {
    // 1. Gunship Battle: Below Zero + enemy hull to 0% -> Done.
    let mut igb = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_IGB_MURADIN_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = igb.on_engage_like_cpp();
    assert!(has_spell(
        &igb.tick_like_cpp(45_000, 100),
        SPELL_IGB_BELOW_ZERO_LIKE_CPP
    ));
    assert!(igb.damage_enemy_gunship_like_cpp(60).is_empty());
    assert!(has_done(&igb.damage_enemy_gunship_like_cpp(40)));

    // 2. Festergut: 3x Inhale Blight -> 4th triggers Pungent Blight!
    let mut fg = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_FESTERGUT_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = fg.on_engage_like_cpp();
    for _ in 0..3 {
        assert!(has_spell(
            &fg.tick_like_cpp(33_500, 80),
            SPELL_FESTERGUT_INHALE_BLIGHT_LIKE_CPP
        ));
    }
    assert!(has_spell(
        &fg.tick_like_cpp(33_500, 50),
        SPELL_FESTERGUT_PUNGENT_BLIGHT_LIKE_CPP
    ));

    // 3. Rotface: 5th ooze merge triggers Unstable Ooze Explosion.
    let mut rf = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_ROTFACE_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = rf.on_engage_like_cpp();
    for _ in 0..4 {
        assert!(rf.on_rotface_ooze_merge_like_cpp().is_empty());
    }
    assert!(has_spell(
        &rf.on_rotface_ooze_merge_like_cpp(),
        SPELL_ROTFACE_UNSTABLE_OOZE_EXPLOSION_LIKE_CPP
    ));

    // 4. Blood Prince Council: Heroic Shadow Prison on engage + Invocation rotation every 45s.
    let mut bpc = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_PRINCE_VALANAR_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic10,
    )
    .unwrap();
    let eng = bpc.on_engage_like_cpp();
    assert!(has_spell(&eng, SPELL_BPC_INVOCATION_VALANAR_LIKE_CPP));
    assert!(has_spell(&eng, SPELL_BPC_SHADOW_PRISON_LIKE_CPP));
    assert!(has_spell(
        &bpc.tick_like_cpp(45_000, 75),
        SPELL_BPC_INVOCATION_KELESETH_LIKE_CPP
    ));
    assert!(has_spell(
        &bpc.tick_like_cpp(45_000, 50),
        SPELL_BPC_INVOCATION_TALDARAM_LIKE_CPP
    ));

    // 5. Blood-Queen Lana'thel: Vampiric Bite at 15s, Air Phase Incite Terror + Bloodbolt Whirl at 127s.
    let mut bql = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_BLOOD_QUEEN_LANATHEL_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = bql.on_engage_like_cpp();
    assert!(has_spell(
        &bql.tick_like_cpp(15_000, 90),
        SPELL_BQL_VAMPIRIC_BITE_LIKE_CPP
    ));
    let air = bql.tick_like_cpp(112_000, 60);
    assert!(has_spell(&air, SPELL_BQL_INCITE_TERROR_LIKE_CPP));
    assert!(has_spell(&air, SPELL_BQL_BLOODBOLT_WHIRL_LIKE_CPP));
    assert_eq!(bql.phase, 2);

    // 6. Valithria Dreamwalker (Heroic): Nightmare Portal at 45s; healed to 100% -> Done + door 201374!
    let mut val = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_VALITHRIA_DREAMWALKER_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic25,
    )
    .unwrap();
    let _ = val.on_engage_like_cpp();
    assert!(has_spell(
        &val.tick_like_cpp(45_000, 65),
        SPELL_VALITHRIA_NIGHTMARE_PORTAL_LIKE_CPP
    ));
    let healed = val.tick_like_cpp(1_000, 100);
    assert!(has_spell(
        &healed,
        SPELL_VALITHRIA_DREAMWALKERS_RAGE_LIKE_CPP
    ));
    assert!(has_done(&healed));

    let map_id = INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP;
    let inst_id = 63_155;
    instance_script_clear_like_cpp(map_id, inst_id);
    assert!(instance_script_register_for_map_like_cpp(map_id, inst_id));
    let mut map = Map::new(u32::from(map_id), inst_id, Default::default(), 300_000);
    let door_guid = ObjectGuid::create_gameobject_like_cpp(1, map_id, 201_374, 1);
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(door_guid);
    go.world_mut().set_map(u32::from(map_id), inst_id).unwrap();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    assert_eq!(
        instance_script_register_door_on_map_like_cpp(
            &mut map, map_id, inst_id, 201_374, door_guid
        ),
        Some(false)
    );
    let (outcome, updated) = instance_script_set_boss_state_on_map_like_cpp(
        &mut map,
        map_id,
        inst_id,
        BOSS_ID_VALITHRIA_DREAMWALKER_LIKE_CPP,
        EncounterStateLikeCpp::Done,
    )
    .unwrap();
    assert_eq!(updated, 1);
    assert!(
        outcome
            .door_states
            .iter()
            .any(|&(e, open)| e == 201_374 && open)
    );
    instance_script_clear_like_cpp(map_id, inst_id);
}

#[test]
fn onyxia_and_malygos_three_phase_encounters_match_cpp() {
    // 1. Onyxia: P1 -> P2 (<=65% HP, summons whelps + Deep Breath) -> P3 (<=40% HP, Bellowing Roar).
    let mut ony = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_ONYXIA_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = ony.on_engage_like_cpp();
    let p2 = ony.tick_like_cpp(1_000, 64);
    assert_eq!(ony.phase, 2);
    assert!(p2.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::SummonCreature { entry, count }
            if *entry == NPC_ONYXIA_WHELP_LIKE_CPP && *count == 10
    )));
    assert!(has_spell(
        &ony.tick_like_cpp(25_000, 50),
        SPELL_ONYXIA_DEEP_BREATH_LIKE_CPP
    ));
    let _ = ony.tick_like_cpp(1_000, 39);
    assert_eq!(ony.phase, 3);
    assert!(has_spell(
        &ony.tick_like_cpp(25_000, 20),
        SPELL_ONYXIA_BELLOWING_ROAR_LIKE_CPP
    ));

    // 2. Malygos: P1 Vortex -> P2 (<=50% HP) -> adds cleared -> P3 Red Drake Surge of Power (25-man).
    let mut maly = WotlkIccExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_MALYGOS_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = maly.on_engage_like_cpp();
    assert!(has_spell(
        &maly.tick_like_cpp(60_000, 75),
        SPELL_MALYGOS_VORTEX_LIKE_CPP
    ));
    let _ = maly.tick_like_cpp(1_000, 49);
    assert_eq!(maly.phase, 2);
    let _ = maly.on_malygos_p2_adds_cleared_like_cpp();
    assert_eq!(maly.phase, 3);
    assert!(has_spell(
        &maly.tick_like_cpp(25_000, 30),
        SPELL_MALYGOS_SURGE_P3_25_LIKE_CPP
    ));
    assert!(has_done(&maly.on_death_like_cpp()));
}
