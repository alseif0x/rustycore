//! Session scenarios exercising spell-state and effect responsibilities.
//!
//! Split out of `session_tests.rs` under #626. Focused children group player
//! power effects, extra attacks, inebriation, reputation, and creature powers.
//! Session-free spell positivity test moved to `wow-world-spell` under #1441 T1.

use super::*;
use crate::handlers::test_support::session_helpers::{
    forced_speed_changes, player_move_flags, player_move_speed, rep_can_swim_to_fly,
};

#[path = "scenarios_spell_state_12/creature_power_effects.rs"]
mod creature_power_effects;
#[path = "scenarios_spell_state_12/extra_attacks.rs"]
mod extra_attacks;
#[path = "scenarios_spell_state_12/inebriate.rs"]
mod inebriate;
#[path = "scenarios_spell_state_12/player_power_effects.rs"]
mod player_power_effects;
#[path = "scenarios_spell_state_12/reputation.rs"]
mod reputation;

#[test]
fn represented_fly_aura_removal_preserves_flags_when_mounted_flight_remains_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    let caster = ObjectGuid::create_player(1, 42);
    let mut spell_store =
        crate::selected_spell_fixtures::canonical_spell_store([(20_035, 0), (20_036, 0)]);
    let fly = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_FLY,
        effect_base_points: 0,
        effect_index: 0,
        ..Default::default()
    };
    let mounted_flight = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED,
        effect_base_points: 60,
        effect_index: 0,
        ..Default::default()
    };
    let mut fly_info = test_spell_info_like_cpp(20_035);
    fly_info.effects = vec![fly.clone()];
    spell_store.insert(20_035, fly_info);
    let mut mounted_flight_info = test_spell_info_like_cpp(20_036);
    mounted_flight_info.effects = vec![mounted_flight.clone()];
    spell_store.insert(20_036, mounted_flight_info);
    session.set_spell_store(Arc::new(spell_store));

    apply_aura_mod(
        &mut session,
        20_035,
        caster,
        &fly,
        RepresentedAuraEffectLikeCpp::Fly,
        30_000,
    )
    .unwrap();
    apply_aura_mod(
        &mut session,
        20_036,
        caster,
        &mounted_flight,
        RepresentedAuraEffectLikeCpp::MountedFlightSpeed,
        30_000,
    )
    .unwrap();
    wow_world_spell::update_represented_flight_flags_for_flight_aura_like_cpp(&mut session, true);
    let fly_slot = session
        .fixtures
        .auras
        .visible_auras
        .iter()
        .find_map(|(&slot, aura)| {
            (aura.represented_effect == Some(RepresentedAuraEffectLikeCpp::Fly)).then_some(slot)
        })
        .unwrap();
    let _ = drain_server_opcodes(&send_rx);

    remove_aura(&mut session, fly_slot).unwrap();

    assert!(
        player_move_flags(&session).contains(MovementFlag::CAN_FLY),
        "C++ keeps CanFly while a mounted-flight aura is still present"
    );
    assert!(rep_can_swim_to_fly(&session));
    let opcodes = drain_server_opcodes(&send_rx);
    assert!(
        !opcodes.contains(&ServerOpcodes::MoveUnsetCanFly),
        "C++ does not unset CanFly until the last SPELL_AURA_FLY/mounted-flight source is gone"
    );
    assert!(
        !opcodes.contains(&ServerOpcodes::MoveDisableTransitionBetweenSwimAndFly),
        "C++ keeps swim-to-fly transition while a mounted-flight aura remains"
    );
}
#[test]
fn represented_mount_removal_removes_capability_speed_aura_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    session.set_mount_capability_store(Arc::new(wow_data::MountCapabilityStore::from_entries([
        wow_data::MountCapabilityEntry {
            id: 77,
            flags: wow_data::MOUNT_CAPABILITY_FLAG_GROUND,
            req_riding_skill: 0,
            req_area_id: 0,
            req_spell_aura_id: 0,
            req_spell_known_id: 0,
            mod_spell_aura_id: 12_346,
            req_map_id: 0,
        },
    ])));
    let mut spell_store =
        crate::selected_spell_fixtures::canonical_spell_store([(100, 0), (12_346, 0)]);
    spell_store.insert(
        12_346,
        wow_data::SpellInfo {
            spell_id: 12_346,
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
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED,
                effect_base_points: 100,
                ..Default::default()
            }],
        },
    );
    let effect = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOUNTED,
        effect_base_points: 77,
        effect_misc_value_1: 0,
        ..Default::default()
    };
    let mut mounted_info = test_spell_info_like_cpp(100);
    mounted_info.effects = vec![effect.clone()];
    spell_store.insert(100, mounted_info);
    session.set_spell_store(Arc::new(spell_store));

    apply_mounted_aura(&mut session, 100, ObjectGuid::EMPTY, &effect).unwrap();
    let _ = drain_server_opcodes(&send_rx);
    let mounted_slot = session
        .fixtures
        .auras
        .visible_auras
        .values()
        .find_map(|aura| {
            (aura.represented_effect == Some(RepresentedAuraEffectLikeCpp::Mounted))
                .then_some(aura.slot)
        })
        .unwrap();

    remove_aura(&mut session, mounted_slot).unwrap();

    assert!(!session.fixtures.auras.visible_auras.values().any(|aura| {
        aura.spell_id == 12_346
            || aura.represented_effect == Some(RepresentedAuraEffectLikeCpp::MountedSpeed)
    }));
    assert_eq!(player_move_speed(&session, UnitMoveTypeLikeCpp::Run), 7.0);
    assert_eq!(forced_speed_changes(&session, UnitMoveTypeLikeCpp::Run), 2);
    assert!(
        drain_server_opcodes(&send_rx).contains(&ServerOpcodes::MoveSetRunSpeed),
        "C++ Unit::SetSpeedRate sends SMSG_MOVE_SET_RUN_SPEED when dismount restores run speed"
    );
}
