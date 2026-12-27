// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.58 Ulduar (14/14 completion) boss encounter scripts.

use wow_core::ObjectGuid;
use wow_entities::{GameObject, MapObjectRecord};
use wow_map::Map;

use crate::boss_encounters::{BossEncounterActionLikeCpp, RaidDifficultyLikeCpp};
use crate::boss_encounters_ulduar_extra::*;
use crate::instance_blueprints::{
    INSTANCE_MAP_ULDUAR_LIKE_CPP, instance_script_register_for_map_like_cpp,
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
fn ulduar_ignis_razorscale_assembly_and_kologarn_match_cpp() {
    // 1. Ignis (25-man): activates Iron Construct at 30s + Strength; shatter decrements counter.
    let mut ignis = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_IGNIS_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = ignis.on_engage_like_cpp();
    let t = ignis.tick_like_cpp(30_000, 90);
    assert!(has_spell(&t, SPELL_IGNIS_ACTIVATE_CONSTRUCT_LIKE_CPP));
    assert!(has_spell(&t, SPELL_IGNIS_STRENGTH_LIKE_CPP));
    assert_eq!(ignis.counter, 1);
    assert!(has_spell(
        &ignis.on_ignis_construct_shattered_like_cpp(),
        SPELL_IGNIS_SHATTER_LIKE_CPP
    ));
    assert_eq!(ignis.counter, 0);

    // 2. Razorscale (10-man): 2 harpoons ground -> StunSelf; 30s takeoff -> <=50% perma-ground P3.
    let mut rs = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_RAZORSCALE_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = rs.on_engage_like_cpp();
    assert!(rs.on_razorscale_harpoon_fired_like_cpp().is_empty());
    assert!(has_spell(
        &rs.on_razorscale_harpoon_fired_like_cpp(),
        SPELL_RAZORSCALE_STUN_SELF_LIKE_CPP
    ));
    assert_eq!(rs.phase, 2);
    let takeoff = rs.tick_like_cpp(30_000, 75);
    assert!(has_spell(
        &takeoff,
        SPELL_RAZORSCALE_FLAME_BREATH_10_LIKE_CPP
    ));
    assert!(has_spell(&takeoff, SPELL_RAZORSCALE_WING_BUFFET_LIKE_CPP));
    assert_eq!(rs.phase, 1);
    let _ = rs.tick_like_cpp(1_000, 49);
    assert_eq!(rs.phase, 3);
    assert!(has_spell(
        &rs.tick_like_cpp(13_000, 40),
        SPELL_RAZORSCALE_FUSE_ARMOR_LIKE_CPP
    ));

    // 3. Assembly of Iron: killing Molgeim & Brundir Supercharges Steelbreaker (last -> Hard Mode + Done).
    let mut asm = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_STEELBREAKER_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    assert!(has_spell(
        &asm.on_engage_like_cpp(),
        SPELL_ASSEMBLY_HIGH_VOLTAGE_LIKE_CPP
    ));
    assert!(has_spell(
        &asm.on_assembly_member_died_like_cpp(NPC_RUNEMASTER_MOLGEIM_LIKE_CPP),
        SPELL_ASSEMBLY_SUPERCHARGE_LIKE_CPP
    ));
    assert!(has_spell(
        &asm.on_assembly_member_died_like_cpp(NPC_STORMCALLER_BRUNDIR_LIKE_CPP),
        SPELL_ASSEMBLY_SUPERCHARGE_LIKE_CPP
    ));
    assert!(has_spell(
        &asm.tick_like_cpp(15_000, 60),
        SPELL_ASSEMBLY_OVERWHELMING_POWER_LIKE_CPP
    ));
    assert!(has_done(
        &asm.on_assembly_member_died_like_cpp(NPC_STEELBREAKER_LIKE_CPP)
    ));
    assert!(asm.hard_mode);

    // 4. Kologarn (25-man): 2 arms -> TwoArmSmash25, 1 arm -> OneArmSmash, 0 -> StoneShout, 45s respawn.
    let mut kolo = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_KOLOGARN_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    let _ = kolo.on_engage_like_cpp();
    assert!(has_spell(
        &kolo.tick_like_cpp(5_000, 95),
        SPELL_KOLOGARN_TWO_ARM_SMASH_25_LIKE_CPP
    ));
    assert!(has_spell(
        &kolo.on_kologarn_arm_died_like_cpp(NPC_KOLOGARN_LEFT_ARM_LIKE_CPP),
        SPELL_KOLOGARN_SUMMON_RUBBLE_LIKE_CPP
    ));
    assert!(has_spell(
        &kolo.tick_like_cpp(15_000, 80),
        SPELL_KOLOGARN_ONE_ARM_SMASH_LIKE_CPP
    ));
    let _ = kolo.on_kologarn_arm_died_like_cpp(NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP);
    assert!(has_spell(
        &kolo.tick_like_cpp(15_000, 65),
        SPELL_KOLOGARN_STONE_SHOUT_LIKE_CPP
    ));
    let respawn = kolo.tick_like_cpp(15_000, 50);
    assert!(respawn.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::SummonCreature { entry, count }
            if *entry == NPC_KOLOGARN_LEFT_ARM_LIKE_CPP && *count == 1
    )));
}

#[test]
fn ulduar_auriaya_hodir_vezax_and_doors_match_cpp() {
    // 5. Auriaya: activates Feral Defender at 60s with 9 lives; death drops essence and decrements to 8.
    let mut auri = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_AURIAYA_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = auri.on_engage_like_cpp();
    assert!(has_spell(
        &auri.tick_like_cpp(60_000, 70),
        SPELL_AURIAYA_ACTIVATE_DEFENDER_LIKE_CPP
    ));
    assert_eq!(auri.counter, 9);
    assert!(has_spell(
        &auri.on_auriaya_defender_died_like_cpp(),
        SPELL_AURIAYA_SUMMON_ESSENCE_LIKE_CPP
    ));
    assert_eq!(auri.counter, 8);
    assert!(has_spell(
        &auri.tick_like_cpp(30_000, 55),
        SPELL_AURIAYA_ACTIVATE_DEFENDER_LIKE_CPP
    ));

    // 6. Hodir (25-man): Hard Mode (Rare Cache) intact for < 3m, shattered at 180s.
    let mut hodir = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_HODIR_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    assert!(has_spell(
        &hodir.on_engage_like_cpp(),
        SPELL_HODIR_BITING_COLD_LIKE_CPP
    ));
    assert!(hodir.hard_mode);
    assert!(has_spell(
        &hodir.tick_like_cpp(60_000, 60),
        SPELL_HODIR_FROZEN_BLOWS_25_LIKE_CPP
    ));
    assert!(hodir.hard_mode);
    let _ = hodir.tick_like_cpp(120_000, 20);
    assert!(!hodir.hard_mode);

    // 7. General Vezax: 6 intact Saronite Vapors summon Animus + Saronite Barrier (Hard Mode).
    let mut vezax = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_GENERAL_VEZAX_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    )
    .unwrap();
    assert!(has_spell(
        &vezax.on_engage_like_cpp(),
        SPELL_VEZAX_AURA_OF_DESPAIR_LIKE_CPP
    ));
    for _ in 0..5 {
        let _ = vezax.tick_like_cpp(30_000, 50);
        assert!(!vezax.hard_mode);
    }
    let animus = vezax.tick_like_cpp(30_000, 45);
    assert!(vezax.hard_mode);
    assert!(vezax.is_vezax_barrier_active_like_cpp());
    assert!(has_spell(&animus, SPELL_VEZAX_SUMMON_ANIMUS_LIKE_CPP));
    assert!(has_spell(&animus, SPELL_VEZAX_SARONITE_BARRIER_LIKE_CPP));
    vezax.on_vezax_animus_died_like_cpp();
    assert!(!vezax.is_vezax_barrier_active_like_cpp());
    assert!(has_done(&vezax.on_death_like_cpp()));

    // Verify killing a vapor blocks Hard Mode.
    let mut vezax_nm = WotlkUlduarExtraBossLikeCpp::for_npc_entry_like_cpp(
        NPC_GENERAL_VEZAX_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    )
    .unwrap();
    let _ = vezax_nm.on_engage_like_cpp();
    vezax_nm.on_vezax_vapor_killed_like_cpp();
    for _ in 0..6 {
        let _ = vezax_nm.tick_like_cpp(30_000, 50);
    }
    assert!(!vezax_nm.hard_mode);

    // Live Map door sync: Assembly -> Archivum (194556), Hodir -> 194634, Vezax -> 194750.
    let map_id = INSTANCE_MAP_ULDUAR_LIKE_CPP;
    let inst_id = 60_358;
    instance_script_clear_like_cpp(map_id, inst_id);
    assert!(instance_script_register_for_map_like_cpp(map_id, inst_id));
    let mut map = Map::new(u32::from(map_id), inst_id, Default::default(), 300_000);
    for (idx, (entry, boss_id)) in [
        (
            GO_ULDUAR_ARCHIVUM_DOOR_LIKE_CPP,
            BOSS_ID_ASSEMBLY_OF_IRON_LIKE_CPP,
        ),
        (GO_ULDUAR_HODIR_DOOR_LIKE_CPP, BOSS_ID_HODIR_LIKE_CPP),
        (
            GO_ULDUAR_VEZAX_DOOR_LIKE_CPP,
            BOSS_ID_GENERAL_VEZAX_LIKE_CPP,
        ),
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
        assert_eq!(updated, 1);
        assert!(
            outcome
                .door_states
                .iter()
                .any(|&(e, open)| e == entry && open)
        );
    }
    instance_script_clear_like_cpp(map_id, inst_id);
}
