//! Session scenarios for CUF profiles, tutorials, and player attack guards (#1441 T4).

use super::*;

#[test]
fn canonical_player_cuf_profiles_follow_active_detached_and_stale_handle_ownership_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 59_198);
    let position = Position::new(3700.0, 1500.0, 120.0, 0.0);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(canonical_player_transfer_test_map_store_like_cpp());
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "CufOwner".to_string(),
        position,
        571,
        1,
        1,
        80,
        0,
    ));
    session
        .ensure_canonical_world_map_for_current_player_like_cpp()
        .expect("initial world map");
    let old_handle = session
        .core
        .player_handle_like_cpp
        .expect("canonical handle");

    assert!(
        session.represented_save_cuf_profiles_like_cpp(vec![cuf_profile_for_save_test(
            "Canonical",
            72
        ),])
    );
    session.mark_represented_cuf_profiles_loaded_like_cpp();
    assert_eq!(
        session
            .represented_load_cuf_profiles_packet_like_cpp()
            .expect("active canonical Player")
            .profiles[0]
            .profile_name,
        "Canonical"
    );

    assert!(session.remove_current_player_from_canonical_current_map_like_cpp());
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .player_residence_like_cpp(old_handle),
        Some(wow_map::PlayerResidenceLikeCpp::Detached)
    );
    assert_eq!(
        session
            .owned_player_cuf_profiles_like_cpp()
            .expect("detached canonical Player")
            .0[0]
            .as_ref()
            .unwrap()
            .profile_name,
        "Canonical"
    );

    let mut replacement = Box::new(Player::new(Some(1), false));
    replacement
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    replacement.gameplay_state_mut().cuf_profiles = vec![
        Some(player_cuf_profile_from_packet_like_cpp(
            cuf_profile_for_save_test("Replacement", 64),
        )),
        None,
        None,
        None,
        None,
    ];
    replacement.gameplay_state_mut().cuf_profiles_loaded = true;
    let replacement_handle = canonical
        .lock()
        .unwrap()
        .install_detached_player_like_cpp(replacement)
        .expect("replacement owner");

    assert!(
        session
            .represented_load_cuf_profiles_packet_like_cpp()
            .is_none()
    );
    assert!(
        !session.represented_save_cuf_profiles_like_cpp(vec![cuf_profile_for_save_test(
            "StaleWrite",
            80
        ),])
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .with_player_like_cpp(replacement_handle, |player| player
                .gameplay_state()
                .cuf_profiles[0]
                .as_ref()
                .unwrap()
                .profile_name
                .clone(),),
        Some("Replacement".to_string())
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .player_residence_like_cpp(old_handle),
        None
    );
}
#[test]
fn tutorial_flags_default_to_zeroes_like_cpp() {
    let (mut session, _, _) = make_session();
    session.lifecycle.load_tutorials_data_values_like_cpp(None);

    assert_eq!(
        session
            .lifecycle
            .tutorial_flags_packet_like_cpp()
            .tutorial_data,
        [0; 8],
        "C++ LoadTutorialsData zeroes _tutorials when account_tutorial has no row"
    );
}
#[test]
fn tutorial_clear_and_reset_match_cpp_actions() {
    let (mut session, _, _) = make_session();
    session
        .lifecycle
        .load_tutorials_data_values_like_cpp(Some([1, 2, 3, 4, 5, 6, 7, 8]));

    assert!(session.apply_tutorial_action_like_cpp(
        wow_packet::packets::misc::TUTORIAL_ACTION_CLEAR_LIKE_CPP,
        None
    ));
    assert_eq!(
        session
            .lifecycle
            .tutorial_flags_packet_like_cpp()
            .tutorial_data,
        [u32::MAX; 8]
    );

    assert!(session.apply_tutorial_action_like_cpp(
        wow_packet::packets::misc::TUTORIAL_ACTION_RESET_LIKE_CPP,
        None
    ));
    assert_eq!(
        session
            .lifecycle
            .tutorial_flags_packet_like_cpp()
            .tutorial_data,
        [0; 8]
    );
}
#[test]
fn player_attack_game_master_typed_player_is_rejected_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let attacker = ObjectGuid::create_player(1, 52);
    let victim = ObjectGuid::create_player(1, 53);

    canonical.lock().unwrap().create_world_map(571, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 571,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        attacker,
        "Warrior".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    let _ = session.ensure_canonical_world_map_for_current_player_like_cpp();

    let mut victim_player = Player::new(Some(9), false);
    victim_player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(victim);
    victim_player
        .unit_mut()
        .world_mut()
        .set_map(571, 0)
        .unwrap();
    victim_player
        .unit_mut()
        .world_mut()
        .relocate(Position::new(11.0, 20.0, 30.0, 0.0));
    victim_player
        .unit_mut()
        .world_mut()
        .object_mut()
        .add_to_world();
    victim_player.set_game_master_like_cpp(true);
    canonical
        .lock()
        .unwrap()
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_player(victim_player).unwrap())
        .unwrap();

    wow_world_entities::start_player_attack_like_cpp(&mut session, victim);

    let guard = canonical.lock().unwrap();
    let map = guard.find_map(571, 0).unwrap().map();
    assert_eq!(
        map.get_typed_player(attacker).unwrap().unit().attacking(),
        None
    );
    assert!(
        !map.get_typed_player(victim)
            .unwrap()
            .unit()
            .has_attacker_like_cpp(attacker)
    );
    assert_eq!(session.fixtures.combat.combat_target, None);
    assert!(!session.fixtures.combat.in_combat);
}
#[test]
fn mounted_player_attack_is_rejected_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player = ObjectGuid::create_player(1, 49);
    let victim = test_creature_guid(18_007);

    canonical.lock().unwrap().create_world_map(571, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 571,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player,
        "Mounted".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    session.set_player_mounted_like_cpp(true);

    wow_world_entities::start_player_attack_like_cpp(&mut session, victim);

    let guard = canonical.lock().unwrap();
    let player_entity = guard
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player)
        .unwrap();
    assert_eq!(player_entity.unit().attacking(), None);
    assert_eq!(player_entity.unit().data().target, ObjectGuid::EMPTY);
    assert_eq!(session.fixtures.combat.combat_target, None);
    assert!(!session.fixtures.combat.in_combat);
}
#[test]
fn player_attack_rejects_canonical_uber_player_flag_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player = ObjectGuid::create_player(1, 62);
    let victim = test_creature_guid(18_013);

    canonical.lock().unwrap().create_world_map(571, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 571,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player,
        "Uber".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    let _ = session.ensure_canonical_world_map_for_current_player_like_cpp();
    session
        .mutate_canonical_player_like_cpp(|player| {
            player.set_player_flag(PLAYER_FLAGS_UBER_LIKE_CPP);
        })
        .unwrap();

    wow_world_entities::start_player_attack_like_cpp(&mut session, victim);

    let guard = canonical.lock().unwrap();
    let player_entity = guard
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(player)
        .unwrap();
    assert_eq!(player_entity.unit().attacking(), None);
    assert_eq!(player_entity.unit().data().target, ObjectGuid::EMPTY);
    assert_eq!(session.fixtures.combat.combat_target, None);
    assert!(!session.fixtures.combat.in_combat);
}
#[tokio::test]
async fn handle_attack_swing_invalid_vehicle_seat_sends_stop_without_start_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let manager = shared_map_manager();
    let canonical = Arc::clone(&manager);
    let player = ObjectGuid::create_player(1, 79);
    let victim = test_creature_guid(18_030);

    canonical.lock().unwrap().create_world_map(0, 0);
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
        player,
        "Passenger".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        0,
        1,
        1,
        80,
        0,
    ));
    session.fixtures.vehicles.player_vehicle_seat_flags_like_cpp = Some(0);
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), victim, 40);

    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&victim);
    wow_world_entities::handle_attack_swing(&mut session, pkt).await;

    let sent = send_rx.try_recv().unwrap();
    let opcode = u16::from_le_bytes([sent[0], sent[1]]);
    assert_eq!(opcode, ServerOpcodes::AttackStop as u16);
    assert!(send_rx.try_recv().is_err());
    assert_eq!(session.fixtures.combat.combat_target, None);
    assert!(!session.fixtures.combat.in_combat);
    let guard = manager.lock().unwrap();
    assert_ne!(
        guard
            .find_creature(0, 0, victim)
            .unwrap()
            .creature
            .ai_state(),
        wow_entities::CreatureAiState::InCombat
    );
}
#[tokio::test]
async fn handle_attack_swing_same_target_no_change_sends_no_stop_or_duplicate_start_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let manager = shared_map_manager();
    let canonical = Arc::clone(&manager);
    let player = ObjectGuid::create_player(1, 81);
    let victim = test_creature_guid(18_032);

    canonical.lock().unwrap().create_world_map(0, 0);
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
        player,
        "Attacker".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        0,
        1,
        1,
        80,
        0,
    ));
    session
        .ensure_canonical_world_map_for_current_player_like_cpp()
        .expect("canonical attacking Player map");
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), victim, 40);

    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&victim);
    wow_world_entities::handle_attack_swing(&mut session, pkt).await;

    let sent = send_rx.try_recv().unwrap();
    let opcode = u16::from_le_bytes([sent[0], sent[1]]);
    assert_eq!(opcode, ServerOpcodes::AttackStart as u16);
    let _ = drain_server_opcodes(&send_rx);

    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&victim);
    wow_world_entities::handle_attack_swing(&mut session, pkt).await;

    assert_eq!(drain_server_opcodes(&send_rx), Vec::<ServerOpcodes>::new());
    assert_eq!(
        crate::session::hub_ref(&session).resolved_combat_target_like_cpp(),
        Some(Some(victim))
    );
    assert_eq!(
        crate::session::hub_ref(&session).resolved_in_combat_like_cpp(),
        Some(true)
    );
}
