//! Spell-state regressions, part 26.
//!
//! Split out of `scenarios_spell_state_12.rs` when that module reached the
//! terminal file limit; the power-drain cases also pin the target-version
//! direct-damage guard in `Unit::SpellDamageBonusTaken`.

use super::*;
use crate::handlers::test_support::session_helpers::{
    add_rep_bpet_packet_info, bpet_summon_toggle, rep_bpet_active_level_criteria,
    rep_bpet_level_criteria,
};

#[path = "scenarios_spell_state_26/creature_negative_damage_taken_aura.rs"]
mod creature_negative_damage_taken_aura;
/// C++ `Spell::EffectPowerDrain` logs the drained power even when the pool is
/// empty and still calls `EnergizeBySpell` for a non-self caster
/// (`SpellEffects.cpp:1090-1101`), so both logs carry zeros rather than being
/// skipped.

#[path = "scenarios_spell_state_26/power_drain_core.rs"]
mod power_drain_core;
#[path = "scenarios_spell_state_26/power_drain_damage_taken.rs"]
mod power_drain_damage_taken;

#[tokio::test]
async fn spell_effect_grant_battle_pet_level_uses_unit_companion_guid_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 224);
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x1A5);
    let creature_guid = ObjectGuid::create_global(HighGuid::Creature, 0, 0xCB02);
    let spell_id = 77_290;

    session.set_player_guid(Some(player_guid));
    install_represented_battle_pet_stat_stores_like_cpp(&mut session);
    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            creature_id: 22,
            display_id: 33,
            breed: 7,
            level: 23,
            exp: 5,
            flags: 6,
            power: 10,
            health: 50,
            max_health: 100,
            speed: 20,
            quality: 3,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);
    assert!(bpet_summon_toggle(&mut session, pet_guid));

    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 0,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_GRANT_BATTLEPET_LEVEL,
                effect_base_points: 2,
                ..Default::default()
            }],
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell_vtm(
        &mut session,
        spell_id,
        creature_guid,
        ObjectGuid::EMPTY,
        wow_packet::packets::spell::SpellCastVisual::default(),
        SpellTargetData {
            flags: 0x2,
            unit: creature_guid,
            ..SpellTargetData::default()
        },
        SpellCastMetadata {
            unit_target_battle_pet_companion_guid: Some(pet_guid),
            ..SpellCastMetadata::default()
        },
    )
    .await
    .expect("represented battle-pet level spell effect should execute");

    let pet = battle_pet(&session, pet_guid).expect("leveled pet");
    assert_eq!(pet.level, MAX_BATTLE_PET_LEVEL_LIKE_CPP);
    assert_eq!(pet.exp, 0);
    assert_eq!(pet.health, 1225);
    assert_eq!(pet.max_health, 1225);
    assert_eq!(
        rep_bpet_level_criteria(&session),
        &[
            RepresentedBattlePetLevelCriteriaLikeCpp {
                species: 11,
                level: 24
            },
            RepresentedBattlePetLevelCriteriaLikeCpp {
                species: 11,
                level: 25
            }
        ]
    );
    assert!(rep_bpet_active_level_criteria(&session).is_empty());
    assert_eq!(
        drain_server_opcodes(&send_rx),
        vec![ServerOpcodes::SpellGo, ServerOpcodes::BattlePetUpdates,]
    );
}
#[tokio::test]
async fn spell_effect_change_battle_pet_quality_is_empty_handler_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 225);
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x1A6);
    let creature_guid = ObjectGuid::create_global(HighGuid::Creature, 0, 0xCB03);
    let spell_id = 77_291;

    session.set_player_guid(Some(player_guid));
    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            level: 23,
            quality: 2,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);
    assert!(bpet_summon_toggle(&mut session, pet_guid));

    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 0,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_CHANGE_BATTLEPET_QUALITY,
                effect_base_points: 3,
                ..Default::default()
            }],
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell_vtm(
        &mut session,
        spell_id,
        creature_guid,
        ObjectGuid::EMPTY,
        wow_packet::packets::spell::SpellCastVisual::default(),
        SpellTargetData {
            flags: 0x2,
            unit: creature_guid,
            ..SpellTargetData::default()
        },
        SpellCastMetadata {
            unit_target_battle_pet_companion_guid: Some(pet_guid),
            ..SpellCastMetadata::default()
        },
    )
    .await
    .expect("represented empty battle-pet quality spell handler should execute");

    let pet = battle_pet(&session, pet_guid).expect("unchanged pet");
    assert_eq!(pet.quality, 2);
    assert_eq!(
        pet.save_info,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged
    );
    assert_eq!(drain_server_opcodes(&send_rx), vec![ServerOpcodes::SpellGo]);
}
