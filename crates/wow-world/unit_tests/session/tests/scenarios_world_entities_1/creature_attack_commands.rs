use super::*;
use crate::handlers::test_support::session_helpers::set_player_map_pos;
use crate::handlers::test_support::session_helpers::set_rep_player_phase_shift;

#[tokio::test]
async fn send_if_visible_creature_command_rechecks_current_phase_and_range_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let source_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 777, 1011);
    let packet_bytes = vec![0xD4, 0x2D, 0xAA];
    let manager = shared_map_manager();
    manager.lock().unwrap().add_creature(
        571,
        0,
        crate::creature_projection::new_runtime_creature_like_cpp(
            source_guid,
            777,
            Position::new(5000.0, 5000.0, 0.0, 0.0),
            100,
            80,
            1,
            2,
            0.0,
            1,
            35,
            0,
            0,
        ),
    );
    session.core.state = SessionState::LoggedIn;
    session.set_canonical_map_manager(Arc::clone(&manager));
    set_player_map_pos(&mut session, 571, Position::ZERO);
    session
        .core
        .client_visible_guids_like_cpp
        .insert(source_guid);

    session
        .session_command_tx()
        .try_send(SessionCommand::SendIfVisibleLikeCpp(
            SendIfVisibleLikeCppCommand {
                queued_at: Instant::now(),
                source_guid,
                map_id: 571,
                instance_id: 0,
                packet_bytes: packet_bytes.clone(),
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(
        send_rx.try_recv().is_err(),
        "C++ MessageDistDeliverer rejects stale HaveAtClient entries outside source range"
    );

    // Into range: the fixture re-adds the creature at the new position (its
    // source grid is not loaded, so a relocation through the map would stay
    // put like C++ `Map::CreatureRelocation`).
    {
        let mut guard = manager.lock().unwrap();
        assert!(guard.remove_creature_any(571, 0, source_guid).is_some());
        assert!(guard.add_creature(
            571,
            0,
            crate::creature_projection::new_runtime_creature_like_cpp(
                source_guid,
                777,
                Position::new(10.0, 0.0, 0.0, 0.0),
                100,
                80,
                1,
                2,
                0.0,
                1,
                35,
                0,
                0,
            )
        ));
    }
    mut_creature(&mut session, source_guid, |creature| {
        *creature.unit_mut().world_mut().phase_shift_mut() = PhaseShift::from_phases([20]);
    });
    set_rep_player_phase_shift(&mut session, PhaseShift::from_phases([10]));
    session
        .session_command_tx()
        .try_send(SessionCommand::SendIfVisibleLikeCpp(
            SendIfVisibleLikeCppCommand {
                queued_at: Instant::now(),
                source_guid,
                map_id: 571,
                instance_id: 0,
                packet_bytes: packet_bytes.clone(),
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(
        send_rx.try_recv().is_err(),
        "C++ MessageDistDeliverer rejects stale HaveAtClient entries outside source phase"
    );

    mut_creature(&mut session, source_guid, |creature| {
        *creature.unit_mut().world_mut().phase_shift_mut() = PhaseShift::from_phases([10]);
    });
    session
        .session_command_tx()
        .try_send(SessionCommand::SendIfVisibleLikeCpp(
            SendIfVisibleLikeCppCommand {
                queued_at: Instant::now(),
                source_guid,
                map_id: 571,
                instance_id: 0,
                packet_bytes: packet_bytes.clone(),
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert_eq!(
        send_rx.try_recv().expect("same phase and range delivers"),
        packet_bytes
    );
    assert!(send_rx.try_recv().is_err(), "no extra packets");
}

/// Future global creature aggro must mirror one map-owned AttackStart into
/// the victim session. C++ anchor: `CreatureAI::MoveInLineOfSight` ->
/// `Creature::CanStartAttack` -> `Unit::SendMeleeAttackStart`.
#[tokio::test]
async fn creature_attack_start_command_sets_combat_and_sends_packet_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let attacker_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 777, 1006);
    let victim_guid = ObjectGuid::create_player(1, 7000);
    session.core.state = SessionState::LoggedIn;
    session.set_player_guid(Some(victim_guid));
    set_player_map_pos(&mut session, 571, Position::ZERO);
    session
        .core
        .client_visible_guids_like_cpp
        .insert(attacker_guid);

    session
        .session_command_tx()
        .try_send(SessionCommand::CreatureAttackStartLikeCpp(
            CreatureAttackStartLikeCppCommand {
                attacker_guid,
                victim_guid,
                previous_victim_guid: None,
                map_id: 571,
                instance_id: 0,
                packet_already_broadcast: false,
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;

    assert_eq!(
        session.fixtures.combat.combat_target, None,
        "incoming attacks must not select the attacker as the player's target"
    );
    assert!(session.fixtures.combat.in_combat);
    let packet = send_rx.try_recv().expect("attack start packet");
    let opcode = u16::from_le_bytes([packet[0], packet[1]]);
    assert_eq!(opcode, ServerOpcodes::AttackStart as u16);
    assert!(send_rx.try_recv().is_err(), "no extra packets");
}

#[tokio::test]
async fn creature_attack_start_command_syncs_combat_when_attacker_is_no_longer_visible_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let attacker_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 777, 1009);
    let victim_guid = ObjectGuid::create_player(1, 7003);
    session.core.state = SessionState::LoggedIn;
    session.set_player_guid(Some(victim_guid));
    set_player_map_pos(&mut session, 571, Position::ZERO);

    session
        .session_command_tx()
        .try_send(SessionCommand::CreatureAttackStartLikeCpp(
            CreatureAttackStartLikeCppCommand {
                attacker_guid,
                victim_guid,
                previous_victim_guid: None,
                map_id: 571,
                instance_id: 0,
                packet_already_broadcast: false,
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;

    assert_eq!(
        session.fixtures.combat.combat_target, None,
        "incoming attacks must not select the attacker as the player's target"
    );
    assert!(session.fixtures.combat.in_combat);
    assert!(
        send_rx.try_recv().is_err(),
        "an attacker no longer visible to the client must not emit AttackStart"
    );
}

#[tokio::test]
async fn creature_attack_start_command_rejects_dead_victim_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let attacker_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 777, 1010);
    let victim_guid = ObjectGuid::create_player(1, 7004);
    session.core.state = SessionState::LoggedIn;
    session.set_player_guid(Some(victim_guid));
    set_player_map_pos(&mut session, 571, Position::ZERO);
    session
        .core
        .client_visible_guids_like_cpp
        .insert(attacker_guid);
    wow_world_entities::set_player_alive_like_cpp(&mut session, false);

    session
        .session_command_tx()
        .try_send(SessionCommand::CreatureAttackStartLikeCpp(
            CreatureAttackStartLikeCppCommand {
                attacker_guid,
                victim_guid,
                previous_victim_guid: None,
                map_id: 571,
                instance_id: 0,
                packet_already_broadcast: false,
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;

    assert_eq!(
        crate::session::hub_ref(&session).resolved_combat_target_like_cpp(),
        Some(None)
    );
    assert_eq!(
        crate::session::hub_ref(&session).resolved_in_combat_like_cpp(),
        Some(false)
    );
    assert!(
        send_rx.try_recv().is_err(),
        "dead victim must not receive attack-start"
    );
}
