//! Session scenarios exercising the represented spell state responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::{
    begin_canonical_player_combat_ref, session_player_health, set_session_player_health,
};

#[path = "scenarios_spell_state_16/heal_absorb.rs"]
mod heal_absorb;
#[path = "scenarios_spell_state_16/healing_and_health_leech.rs"]
mod healing_and_health_leech;
#[path = "scenarios_spell_state_16/honor_effects.rs"]
mod honor_effects;
#[path = "scenarios_spell_state_16/kill_credit.rs"]
mod kill_credit;
#[path = "scenarios_spell_state_16/pet_dismissal.rs"]
mod pet_dismissal;

#[tokio::test]
async fn spell_sanctuary_outside_dungeon_stops_player_pve_combat_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let spell_id = 790_i32;
    let player_guid = ObjectGuid::create_player(1, 790);
    let creature_guid = test_creature_guid(18_790);
    let position = Position::new(10.0, 10.0, 0.0, 0.0);
    let manager = shared_map_manager();
    let canonical = Arc::clone(&manager);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 0,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "SanctuaryTarget".to_string(),
        position,
        0,
        1,
        1,
        80,
        0,
    ));
    set_session_player_health(&mut session, 100, 100);
    add_canonical_test_player_on_map(&canonical, player_guid, position, 0, 0);
    add_canonical_test_creature_indexed_on_map_with_level(
        &canonical,
        creature_guid,
        9001,
        position,
        0,
        0,
        80,
    );
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), creature_guid, 100);
    session.fixtures.combat.combat_target = Some(creature_guid);
    session.fixtures.combat.in_combat = true;
    assert!(begin_canonical_player_combat_ref(
        &mut session,
        player_guid,
        creature_guid,
        false,
        false,
        false,
    ));
    mut_creature(&mut session, creature_guid, |creature| {
        creature.enter_combat(player_guid);
        creature
            .unit_mut()
            .subsystems_mut()
            .combat
            .add_threat(player_guid, 40.0);
    })
    .unwrap();
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        threat_spell_info_like_cpp(
            spell_id,
            wow_data::spell::spell_effect_types::SPELL_EFFECT_SANCTUARY,
            0,
        ),
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell(&mut session, spell_id, player_guid)
        .await
        .expect("represented EffectSanctuary should execute");

    assert_eq!(session.fixtures.combat.combat_target, None);
    assert!(!session.fixtures.combat.in_combat);
    {
        let canonical_guard = canonical.lock().unwrap();
        let map = canonical_guard.find_map(0, 0).unwrap().map();
        let player = map.get_typed_player(player_guid).unwrap();
        let creature = map
            .with_creature_like_cpp(creature_guid, Clone::clone)
            .unwrap();
        assert!(!player.unit().subsystems().combat.has_pve_combat());
        assert!(
            !creature
                .unit()
                .subsystems()
                .combat
                .is_in_combat_with(player_guid)
        );
    }
    let world_combat_target = manager
        .lock()
        .unwrap()
        .find_creature(0, 0, creature_guid)
        .unwrap()
        .creature
        .ai_ownership()
        .combat_target;
    assert_eq!(world_combat_target, None);
    assert_eq!(drain_server_opcodes(&send_rx), vec![ServerOpcodes::SpellGo]);
}
#[tokio::test]
async fn spell_effect_heal_negative_amount_is_noop_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let spell_id = 722_i32;
    let player_guid = ObjectGuid::create_player(1, 47);
    session.set_player_guid(Some(player_guid));
    set_session_player_health(&mut session, 50, 100);
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL,
            effect_base_points: -10,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell(&mut session, spell_id, player_guid)
        .await
        .expect("negative represented heal should execute as C++ no-op effect");

    assert_eq!(session_player_health(&session), 50);
    let opcodes = drain_server_opcodes(&send_rx);
    assert_eq!(opcodes, vec![ServerOpcodes::SpellGo]);
}
#[tokio::test]
async fn spell_heal_mechanical_effect_row_heals_player_like_cpp_without_type_gate() {
    let (mut session, _, send_rx) = make_session();
    let spell_id = 742_i32;
    let player_guid = ObjectGuid::create_player(1, 59);
    session.set_player_guid(Some(player_guid));
    set_session_player_health(&mut session, 40, 100);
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
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL,
                effect_base_points: 35,
                ..Default::default()
            }],
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell(&mut session, spell_id, player_guid)
        .await
        .expect("represented mechanical heal effect row should execute");

    assert_eq!(session_player_health(&session), 75);
    let packets = drain_server_packet_bytes(&send_rx);
    let opcodes: Vec<_> = packets
        .iter()
        .map(|bytes| {
            wow_packet::WorldPacket::from_bytes(bytes)
                .server_opcode()
                .expect("server opcode")
        })
        .collect();
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellHealLog,
            ServerOpcodes::UpdateObject,
        ]
    );
    // C++ `Unit::SendHealSpellLog` (`Unit.cpp:6538-6555`): the target and caster
    // GUIDs, the spell, the requested heal, its original, the over-heal the
    // health cap discarded and the absent supporters/heal-absorb/crit.
    let log_bytes = packets
        .iter()
        .find(|bytes| {
            wow_packet::WorldPacket::from_bytes(bytes).server_opcode()
                == Some(ServerOpcodes::SpellHealLog)
        })
        .expect("heal log packet");
    let mut log = wow_packet::WorldPacket::from_bytes(log_bytes);
    log.read_uint16().expect("opcode");
    assert_eq!(log.read_packed_guid().expect("target"), player_guid);
    assert_eq!(log.read_packed_guid().expect("caster"), player_guid);
    assert_eq!(log.read_int32().expect("spell id"), spell_id);
    assert_eq!(log.read_int32().expect("health"), 35);
    assert_eq!(log.read_int32().expect("original heal"), 35);
    assert_eq!(log.read_int32().expect("over heal"), 0);
    assert_eq!(log.read_int32().expect("absorbed"), 0);
    assert_eq!(log.read_uint32().expect("supporters"), 0);
    assert!(!log.has_bit().expect("crit"));
    assert!(!log.has_bit().expect("crit roll made"));
    assert!(!log.has_bit().expect("crit roll needed"));
    assert!(!log.has_bit().expect("has log data"));
    assert!(!log.has_bit().expect("content tuning"));
    assert!(log.is_empty());
}
#[tokio::test]
async fn spell_heal_mechanical_negative_amount_is_noop_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let spell_id = 744_i32;
    let player_guid = ObjectGuid::create_player(1, 61);
    session.set_player_guid(Some(player_guid));
    set_session_player_health(&mut session, 50, 100);
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL,
            effect_base_points: -10,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell(&mut session, spell_id, player_guid)
        .await
        .expect("negative represented mechanical heal should execute as C++ no-op effect");

    assert_eq!(session_player_health(&session), 50);
    assert_eq!(drain_server_opcodes(&send_rx), vec![ServerOpcodes::SpellGo]);
}
