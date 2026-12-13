//! Movement handlers regression scenarios, part 3 of 3.
//!
//! Moved out of the movement.rs root under #654; every test is unchanged.

use super::*;
#[allow(unused_imports)]
use crate::canonical_creature_fixtures::*;
use wow_world_entities::{
    apply_move_set_vehicle_rec_id_ack_like_cpp, handle_move_spline_done_taxi_like_cpp,
    handle_movement_force_mod_magnitude_ack_like_cpp, record_validated_movement_ack_like_cpp,
    sanitize_movement_info_flags_represented_like_cpp,
};

#[test]
fn transport_membership_reconciles_map_owner_on_attach_switch_and_detach_like_cpp() {
    let mut session = make_session();
    let canonical = std::sync::Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
    let player_guid = ObjectGuid::create_player(1, 1_080);
    let first_transport = ObjectGuid::create_transport(HighGuid::Transport, 1_081);
    let second_transport = ObjectGuid::create_transport(HighGuid::Transport, 1_082);
    install_canonical_player_and_transports_for_test(
        &canonical,
        player_guid,
        &[first_transport, second_transport],
    );
    session.set_canonical_map_manager(std::sync::Arc::clone(&canonical));
    session.set_player_guid(Some(player_guid));

    assert_eq!(
        reconcile_player_transport_membership(&session, player_guid, Some(first_transport),),
        wow_world_core::session::MovementTransportMembershipLikeCpp::Attached(first_transport)
    );
    {
        let manager = canonical.lock().unwrap();
        let map = manager.find_map(571, 0).unwrap().map();
        assert!(
            map.get_typed_transport_like_cpp(first_transport)
                .unwrap()
                .passengers()
                .contains(&player_guid)
        );
    }

    assert_eq!(
        reconcile_player_transport_membership(&session, player_guid, Some(second_transport),),
        wow_world_core::session::MovementTransportMembershipLikeCpp::Attached(second_transport)
    );
    let manager = canonical.lock().unwrap();
    let map = manager.find_map(571, 0).unwrap().map();
    assert!(
        !map.get_typed_transport_like_cpp(first_transport)
            .unwrap()
            .passengers()
            .contains(&player_guid)
    );
    assert!(
        map.get_typed_transport_like_cpp(second_transport)
            .unwrap()
            .passengers()
            .contains(&player_guid)
    );
    drop(manager);

    assert_eq!(
        reconcile_player_transport_membership(&session, player_guid, None),
        wow_world_core::session::MovementTransportMembershipLikeCpp::Detached
    );
    let manager = canonical.lock().unwrap();
    let map = manager.find_map(571, 0).unwrap().map();
    assert!(
        map.get_typed_transport_like_cpp(second_transport)
            .unwrap()
            .passengers()
            .is_empty()
    );
}

#[test]
fn transport_membership_resets_when_requested_transport_is_not_canonical_like_cpp() {
    let mut session = make_session();
    let canonical = std::sync::Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
    let player_guid = ObjectGuid::create_player(1, 1_083);
    let missing_transport = ObjectGuid::create_transport(HighGuid::Transport, 1_084);
    install_canonical_player_and_transports_for_test(&canonical, player_guid, &[]);
    session.set_canonical_map_manager(canonical);
    session.set_player_guid(Some(player_guid));

    assert_eq!(
        reconcile_player_transport_membership(&session, player_guid, Some(missing_transport),),
        wow_world_core::session::MovementTransportMembershipLikeCpp::Detached
    );
    assert_eq!(
        crate::session::hub_ref(&session).player_transport_guid_like_cpp(),
        None
    );
}

#[tokio::test]
async fn handle_move_set_vehicle_rec_ack_does_not_record_generic_ack_like_cpp() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 78);
    session.set_player_guid(Some(guid));

    move_set_vehicle_rec_id_ack(
        &mut session,
        ClientOpcodes::MoveSetVehicleRecIdAck,
        wow_packet::packets::vehicle::MoveSetVehicleRecIdAck {
            data: wow_packet::packets::movement::MovementAck {
                status: MovementInfo {
                    guid: ObjectGuid::create_player(1, 79),
                    flags: MovementFlag::HOVER | MovementFlag::WATER_WALK,
                    position: wow_core::Position::new(f32::NAN, 20.0, 30.0, 1.5),
                    ..MovementInfo::default()
                },
                ack_index: 79,
            },
            vehicle_rec_id: 123,
        },
    )
    .await;

    assert!(movement_ack_events(&session).is_empty());
}

#[tokio::test]
async fn move_time_skipped_broadcasts_skip_time_to_other_players_like_cpp() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 43);
    let registry = std::sync::Arc::new(crate::session::directory::PlayerRegistry::default());
    let (self_tx, self_rx) = flume::bounded(1);
    let (other_tx, other_rx) = flume::bounded(1);
    let (self_command_tx, self_command_rx) = flume::bounded(1);
    let (other_command_tx, other_command_rx) = flume::bounded(1);

    session.set_player_guid(Some(guid));
    session.set_player_registry(std::sync::Arc::clone(&registry));
    set_player_pos(&mut session, wow_core::Position::ZERO);
    crate::session::hub_mut(&mut session).set_player_movement_time_like_cpp(100);
    registry.register_or_replace(
        guid,
        broadcast_info_with_command(guid, self_tx, self_command_tx),
        Default::default(),
    );
    registry.register_or_replace(
        other_guid,
        broadcast_info_with_command(other_guid, other_tx, other_command_tx),
        Default::default(),
    );

    move_time_skipped(
        &mut session,
        wow_packet::packets::movement::MoveTimeSkipped {
            mover_guid: guid,
            time_skipped: 25,
        },
    )
    .await;

    assert!(self_rx.try_recv().is_err());
    assert!(other_rx.try_recv().is_err());
    assert!(self_command_rx.try_recv().is_err());
    let command = other_command_rx
        .try_recv()
        .expect("visible movement-set command");
    let crate::session::mailbox::SessionCommand::SendIfVisibleLikeCpp(command) = command else {
        panic!("expected SendIfVisibleLikeCpp move-skip-time command");
    };
    assert_eq!(command.source_guid, guid);
    let bytes = command.packet_bytes;
    let pkt = wow_packet::WorldPacket::from_bytes(&bytes);
    assert_eq!(
        pkt.server_opcode(),
        Some(wow_constants::ServerOpcodes::MoveSkipTime)
    );
    assert_eq!(player_move_time(&session), 125);
}

#[tokio::test]
async fn move_time_skipped_updates_and_routes_from_controlled_mover_like_cpp() {
    let mut session = make_session();
    let player_guid = ObjectGuid::create_player(1, 44);
    let mover_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 779, 1_244);
    let observer_guid = ObjectGuid::create_player(1, 45);
    let player_position = Position::new(1_000.0, 1_000.0, 0.0, 0.0);
    let mover_position = Position::new(10.0, 20.0, 0.0, 0.0);
    let manager = shared_canonical_map_manager();
    let registry = Arc::new(crate::session::directory::PlayerRegistry::default());
    let (self_tx, _self_rx) = flume::bounded(1);
    let (observer_tx, _observer_rx) = flume::bounded(1);
    let (self_command_tx, self_command_rx) = flume::bounded(1);
    let (observer_command_tx, observer_command_rx) = flume::bounded(1);

    session.set_player_guid(Some(player_guid));
    session.set_player_moved_unit_guid_like_cpp(mover_guid);
    set_player_pos(&mut session, player_position);
    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));

    manager.lock().unwrap().add_creature(
        0,
        0,
        crate::creature_projection::new_runtime_creature_like_cpp(
            mover_guid,
            779,
            mover_position,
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

    install_canonical_player_on_map_zero_for_test(&manager, player_guid, player_position);
    let mut self_info = broadcast_info_with_command(player_guid, self_tx, self_command_tx);
    self_info.placement.position = player_position;
    registry.register_or_replace(player_guid, self_info, Default::default());
    let mut observer_info =
        broadcast_info_with_command(observer_guid, observer_tx, observer_command_tx);
    observer_info.placement.position = mover_position;
    registry.register_or_replace(observer_guid, observer_info, Default::default());

    move_time_skipped(
        &mut session,
        wow_packet::packets::movement::MoveTimeSkipped {
            mover_guid,
            time_skipped: 25,
        },
    )
    .await;

    let movement_time = manager
        .lock()
        .unwrap()
        .find_creature(0, 0, mover_guid)
        .expect("controlled mover")
        .creature
        .unit()
        .movement_time_like_cpp();
    assert_eq!(movement_time, 25);
    assert!(self_command_rx.try_recv().is_err());
    let command = observer_command_rx
        .try_recv()
        .expect("observer near the controlled mover");
    let crate::session::mailbox::SessionCommand::SendIfVisibleLikeCpp(command) = command else {
        panic!("expected SendIfVisibleLikeCpp move-skip-time command");
    };
    assert_eq!(command.source_guid, mover_guid);
    let packet = wow_packet::WorldPacket::from_bytes(&command.packet_bytes);
    assert_eq!(
        packet.server_opcode(),
        Some(wow_constants::ServerOpcodes::MoveSkipTime)
    );
}

#[tokio::test]
async fn movement_force_acks_validate_and_route_from_controlled_mover_like_cpp() {
    let mut session = make_session();
    let player_guid = ObjectGuid::create_player(1, 46);
    let mover_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 780, 1_245);
    let observer_guid = ObjectGuid::create_player(1, 47);
    let player_position = Position::new(1_000.0, 1_000.0, 0.0, 0.0);
    let mover_position = Position::new(10.0, 20.0, 0.0, 0.0);
    let manager = shared_canonical_map_manager();
    let registry = Arc::new(crate::session::directory::PlayerRegistry::default());
    let (self_tx, _self_rx) = flume::bounded(1);
    let (observer_tx, _observer_rx) = flume::bounded(1);
    let (self_command_tx, self_command_rx) = flume::bounded(1);
    let (observer_command_tx, observer_command_rx) = flume::bounded(4);

    session.set_player_guid(Some(player_guid));
    session.set_player_moved_unit_guid_like_cpp(mover_guid);
    set_player_pos(&mut session, player_position);
    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));

    let mut mover = crate::creature_projection::new_runtime_creature_like_cpp(
        mover_guid,
        780,
        mover_position,
        100,
        80,
        1,
        2,
        0.0,
        1,
        35,
        0,
        0,
    );
    mover
        .unit_mut()
        .set_movement_force_mod_magnitude_like_cpp(1.25);
    manager.lock().unwrap().add_creature(0, 0, mover);

    install_canonical_player_on_map_zero_for_test(&manager, player_guid, player_position);
    let mut self_info = broadcast_info_with_command(player_guid, self_tx, self_command_tx);
    self_info.placement.position = player_position;
    registry.register_or_replace(player_guid, self_info, Default::default());
    let mut observer_info =
        broadcast_info_with_command(observer_guid, observer_tx, observer_command_tx);
    observer_info.placement.position = mover_position;
    registry.register_or_replace(observer_guid, observer_info, Default::default());

    let force_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 9, 89);
    let force = wow_packet::packets::movement::MovementForce {
        id: force_guid,
        origin: [1.0, 2.0, 3.0],
        direction: [4.0, 5.0, 6.0],
        transport_id: 0,
        magnitude: 7.0,
        unused_910: 0,
        force_type: wow_packet::packets::movement::MovementForceType::Gravity,
    };
    let status = MovementInfo {
        guid: mover_guid,
        time: 1_000,
        position: mover_position,
        ..MovementInfo::default()
    };

    move_apply_movement_force_ack(
        &mut session,
        wow_packet::packets::movement::MoveApplyMovementForceAck {
            ack: wow_packet::packets::movement::MovementAck {
                status: status.clone(),
                ack_index: 46,
            },
            force: force.clone(),
        },
    )
    .await;
    let command = observer_command_rx
        .try_recv()
        .expect("observer near controlled mover receives apply force update");
    let crate::session::mailbox::SessionCommand::SendIfVisibleLikeCpp(command) = command else {
        panic!("expected SendIfVisibleLikeCpp apply-force command");
    };
    assert_eq!(command.source_guid, mover_guid);
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&command.packet_bytes).server_opcode(),
        Some(wow_constants::ServerOpcodes::MoveUpdateApplyMovementForce)
    );

    move_remove_movement_force_ack(
        &mut session,
        wow_packet::packets::movement::MoveRemoveMovementForceAck {
            ack: wow_packet::packets::movement::MovementAck {
                status: status.clone(),
                ack_index: 47,
            },
            id: force_guid,
        },
    )
    .await;
    let command = observer_command_rx
        .try_recv()
        .expect("observer near controlled mover receives remove force update");
    let crate::session::mailbox::SessionCommand::SendIfVisibleLikeCpp(command) = command else {
        panic!("expected SendIfVisibleLikeCpp remove-force command");
    };
    assert_eq!(command.source_guid, mover_guid);
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&command.packet_bytes).server_opcode(),
        Some(wow_constants::ServerOpcodes::MoveUpdateRemoveMovementForce)
    );

    set_move_force_mod_mag_changes(&mut session, 1);
    session
        .handle_movement_speed_ack(
            ClientOpcodes::MoveSetModMovementForceMagnitudeAck,
            wow_packet::packets::movement::MovementSpeedAck {
                ack: wow_packet::packets::movement::MovementAck {
                    status,
                    ack_index: 48,
                },
                speed: 1.25,
            },
        )
        .await;
    let command = observer_command_rx
        .try_recv()
        .expect("observer near controlled mover receives magnitude update");
    let crate::session::mailbox::SessionCommand::SendIfVisibleLikeCpp(command) = command else {
        panic!("expected SendIfVisibleLikeCpp magnitude command");
    };
    assert_eq!(command.source_guid, mover_guid);
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&command.packet_bytes).server_opcode(),
        Some(wow_constants::ServerOpcodes::MoveUpdateModMovementForceMagnitude)
    );

    move_knock_back_ack(
        &mut session,
        wow_packet::packets::movement::MoveKnockBackAck {
            ack: wow_packet::packets::movement::MovementAck {
                status: MovementInfo {
                    guid: mover_guid,
                    time: 1_001,
                    position: mover_position,
                    ..MovementInfo::default()
                },
                ack_index: 49,
            },
            speeds: None,
        },
    )
    .await;
    let command = observer_command_rx
        .try_recv()
        .expect("observer receives knockback update from the Player source");
    let crate::session::mailbox::SessionCommand::SendIfVisibleLikeCpp(command) = command else {
        panic!("expected SendIfVisibleLikeCpp knockback command");
    };
    assert_eq!(command.source_guid, player_guid);
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&command.packet_bytes).server_opcode(),
        Some(wow_constants::ServerOpcodes::MoveUpdateKnockBack)
    );

    move_apply_movement_force_ack(
        &mut session,
        wow_packet::packets::movement::MoveApplyMovementForceAck {
            ack: wow_packet::packets::movement::MovementAck {
                status: MovementInfo {
                    guid: player_guid,
                    time: 1_001,
                    position: player_position,
                    ..MovementInfo::default()
                },
                ack_index: 50,
            },
            force,
        },
    )
    .await;
    assert!(
        observer_command_rx.try_recv().is_err(),
        "a force ACK for a non-active mover must not publish"
    );
    assert!(self_command_rx.try_recv().is_err());
}

/// #1263 F6-8E-2: without a canonical Player map key the controlled-mover
/// queries resolve nothing (base semantics), even though the creature sits on
/// the bootstrap key `(map, 0)`; with the Player placed they resolve it.
#[test]
fn controlled_mover_queries_need_the_canonical_player_map_key_like_cpp() {
    let mut session = make_session();
    let player_guid = ObjectGuid::create_player(1, 46);
    let mover_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 781, 1_246);
    let mover_position = Position::new(10.0, 20.0, 0.0, 0.0);
    let manager = shared_canonical_map_manager();
    session.set_player_guid(Some(player_guid));
    session.set_canonical_map_manager(Arc::clone(&manager));
    manager.lock().unwrap().add_creature(
        0,
        0,
        crate::creature_projection::new_runtime_creature_like_cpp(
            mover_guid,
            781,
            mover_position,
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

    let hub = crate::session::hub_ref(&session);
    assert_eq!(hub.mover_position_like_cpp(mover_guid), None);
    assert_eq!(hub.mover_spline_finalized_like_cpp(mover_guid), None);
    assert_eq!(
        hub.mover_movement_force_mod_magnitude_like_cpp(mover_guid),
        None
    );

    install_canonical_player_on_map_zero_for_test(
        &manager,
        player_guid,
        Position::new(1.0, 2.0, 0.0, 0.0),
    );
    let hub = crate::session::hub_ref(&session);
    assert_eq!(
        hub.mover_position_like_cpp(mover_guid),
        Some(mover_position)
    );
    assert_eq!(hub.mover_spline_finalized_like_cpp(mover_guid), Some(true));
}

#[tokio::test]
async fn movement_speed_ack_correction_matches_legacy_no_resync_packet() {
    let (mut session, send_rx) = make_session_with_send_rx();
    let guid = ObjectGuid::create_player(1, 42);
    session.set_player_guid(Some(guid));
    set_player_move_speed_rate(&mut session, UnitMoveTypeLikeCpp::Run, 1.0);

    session
        .handle_movement_speed_ack(
            ClientOpcodes::MoveForceRunSpeedChangeAck,
            wow_packet::packets::movement::MovementSpeedAck {
                ack: wow_packet::packets::movement::MovementAck {
                    status: MovementInfo {
                        guid,
                        time: 1_000,
                        position: wow_core::Position::new(10.0, 20.0, 30.0, 1.5),
                        ..MovementInfo::default()
                    },
                    ack_index: 10,
                },
                speed: 6.0,
            },
        )
        .await;

    let corrected = move_speed_ack_events(&session).last().unwrap();
    assert_eq!(corrected.expected_speed, Some(7.0));
    assert_eq!(corrected.action, MovementSpeedAckActionLikeCpp::Corrected);
    assert!(
        send_rx.try_recv().is_err(),
        "legacy C++ calls SetSpeedRate(GetSpeedRate()), but Unit::SetSpeedRate returns early when the rate is unchanged"
    );
}

#[test]
fn movement_force_magnitude_ack_matches_cpp_counter_validation() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    session.set_player_guid(Some(guid));
    set_move_force_mod_mag_changes(&mut session, 1);
    set_move_force_mod_mag(&mut session, 1.25);
    let mut ack = wow_packet::packets::movement::MovementAck {
        status: MovementInfo {
            guid,
            time: 1_000,
            position: wow_core::Position::new(10.0, 20.0, 30.0, 1.5),
            ..MovementInfo::default()
        },
        ack_index: 11,
    };

    assert!(handle_movement_force_mod_magnitude_ack_like_cpp(
        &mut session,
        ClientOpcodes::MoveSetModMovementForceMagnitudeAck,
        &mut ack,
        1.25,
    ));
    let accepted = move_speed_ack_events(&session).last().unwrap();
    assert_eq!(accepted.action, MovementSpeedAckActionLikeCpp::Accepted);
    assert_eq!(accepted.remaining_forced_changes, Some(0));

    set_move_force_mod_mag_changes(&mut session, 1);
    assert!(!handle_movement_force_mod_magnitude_ack_like_cpp(
        &mut session,
        ClientOpcodes::MoveSetModMovementForceMagnitudeAck,
        &mut ack,
        1.5,
    ));
    let kicked = move_speed_ack_events(&session).last().unwrap();
    assert_eq!(kicked.action, MovementSpeedAckActionLikeCpp::Kicked);
    assert!(session.is_disconnecting());
}

#[test]
fn move_spline_done_taxi_final_cleanup_matches_cpp_represented_side_effects() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    session.set_player_guid(Some(guid));
    set_player_pos(&mut session, wow_core::Position::new(1.0, 2.0, 30.0, 0.5));
    crate::session::hub_mut(&mut session).set_fall_information_like_cpp(1_200, 120.0);
    set_taxi_destinations(&mut session, vec![100]);
    set_taxi_cleanup_state(
        &mut session,
        UnitFlags::REMOVE_CLIENT_CONTROL | UnitFlags::ON_TAXI,
        true,
    );
    crate::session::hub_mut(&mut session).set_player_pvp_hostile_like_cpp(true);

    let mut status = MovementInfo {
        guid,
        time: 1_000,
        position: wow_core::Position::new(1.0, 2.0, 30.0, 0.5),
        ..MovementInfo::default()
    };

    let action = handle_move_spline_done_taxi_like_cpp(&mut session, &mut status, 55);
    assert_eq!(action, MoveSplineDoneTaxiActionLikeCpp::FinalCleanup);
    assert!(session_taxi_destinations(&session).is_empty());
    assert!(!taxi_mounted(&session));
    assert_eq!(taxi_unit_flags(&session), UnitFlags::empty());
    assert_eq!(fall_information(&session), (0, 30.0));
    let event = crate::handlers::test_support::session_shim_helpers_11::move_spline_done_taxi_events_like_cpp(&session)
        .last()
        .unwrap();
    assert!(event.honorless_target_cast);
}

#[test]
fn move_spline_done_taxi_far_teleport_matches_cpp_represented_branch() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    session.set_player_guid(Some(guid));
    set_player_map_pos(&mut session, 0, wow_core::Position::new(1.0, 2.0, 3.0, 1.0));
    set_taxi_destinations(&mut session, vec![10, 20]);
    s13::set_taxi_node_map_id_like_cpp(&mut session, 20, 1);
    set_taxi_flight_state(
        &mut session,
        RepresentedTaxiFlightNodeLikeCpp {
            map_id: 0,
            position: wow_core::Position::new(5.0, 6.0, 7.0, 1.0),
            teleport_flag: false,
        },
        Some(RepresentedTaxiFlightNodeLikeCpp {
            map_id: 1,
            position: wow_core::Position::new(50.0, 60.0, 70.0, 1.0),
            teleport_flag: false,
        }),
    );

    let mut status = MovementInfo {
        guid,
        time: 1_000,
        position: wow_core::Position::new(1.0, 2.0, 3.0, 1.0),
        ..MovementInfo::default()
    };

    let action = handle_move_spline_done_taxi_like_cpp(&mut session, &mut status, 56);
    assert_eq!(action, MoveSplineDoneTaxiActionLikeCpp::TeleportRequested);
    assert_eq!(session.core.player_map_id_like_cpp(), 1);
    assert_eq!(
        session_player_pos(&session).unwrap(),
        wow_core::Position::new(50.0, 60.0, 70.0, 1.0)
    );
    let event = crate::handlers::test_support::session_shim_helpers_11::move_spline_done_taxi_events_like_cpp(&session)
        .last()
        .unwrap();
    assert_eq!(event.destination_node_id, Some(20));
    assert_eq!(event.teleport_map_id, Some(1));
    assert_eq!(
        event.teleport_position,
        Some(wow_core::Position::new(50.0, 60.0, 70.0, 1.0))
    );
}

#[test]
fn move_teleport_ack_applies_near_teleport_cpp_side_effects() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    let destination = wow_core::Position::new(12.0, 13.0, 14.0, 1.5);
    session.set_player_guid(Some(guid));
    set_player_map_pos(&mut session, 0, wow_core::Position::new(1.0, 2.0, 3.0, 0.5));
    crate::session::hub_mut(&mut session).set_fall_information_like_cpp(1_200, 80.0);
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(10, 11);
    set_player_pvp_state(&mut session, true, false, false);
    set_near_teleport_pending(&mut session, true, Some((0, destination)), Some((20, 21)));

    let action =
        wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, guid, 77, 1_234);
    assert_eq!(action, MoveTeleportAckActionLikeCpp::Accepted);
    assert!(!crate::session::hub_ref(&session).near_teleport_pending_like_cpp());
    assert_eq!(session_player_pos(&session), Some(destination));
    assert_eq!(fall_information(&session), (0, 14.0));
    assert_eq!(
        crate::session::hub_ref(&session).player_zone_area_like_cpp(),
        Some((20, 21))
    );
    assert_eq!(temp_pet_resummon_requests(&session), 1);
    assert_eq!(crate::handlers::test_support::session_shim_helpers_11::delayed_operations_processed_like_cpp(&session), 1);

    let event = teleport_ack_events(&session).last().unwrap();
    assert_eq!(event.action, MoveTeleportAckActionLikeCpp::Accepted);
    assert_eq!(event.old_zone_id, Some(10));
    assert_eq!(event.new_zone_id, Some(20));
    assert!(event.honorless_target_cast);
    assert!(!event.pvp_disabled);
    assert!(event.pet_resummon_requested);
    assert!(event.delayed_operations_processed);
}

#[test]
fn move_teleport_ack_ignores_wrong_or_missing_near_teleport_like_cpp() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 43);
    let original_position = wow_core::Position::new(1.0, 2.0, 3.0, 0.5);
    session.set_player_guid(Some(guid));
    set_player_map_pos(&mut session, 0, original_position);

    let action = wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, guid, 1, 2);
    assert_eq!(action, MoveTeleportAckActionLikeCpp::NotBeingTeleportedNear);
    assert_eq!(session_player_pos(&session), Some(original_position));

    set_near_teleport_pending(
        &mut session,
        true,
        Some((0, wow_core::Position::new(9.0, 9.0, 9.0, 0.0))),
        Some((30, 31)),
    );
    let action =
        wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, other_guid, 3, 4);
    assert_eq!(action, MoveTeleportAckActionLikeCpp::WrongMover);
    assert!(crate::session::hub_ref(&session).near_teleport_pending_like_cpp());
    assert_eq!(session_player_pos(&session), Some(original_position));
    assert_eq!(temp_pet_resummon_requests(&session), 0);
    assert_eq!(crate::handlers::test_support::session_shim_helpers_11::delayed_operations_processed_like_cpp(&session), 0);
}

#[test]
fn validate_movement_info_sanitizes_representable_cpp_flag_violations() {
    let session = make_session();
    let mut info = MovementInfo {
        flags: MovementFlag::FORWARD
            | MovementFlag::BACKWARD
            | MovementFlag::LEFT
            | MovementFlag::RIGHT
            | MovementFlag::ASCENDING
            | MovementFlag::DESCENDING
            | MovementFlag::HOVER
            | MovementFlag::WATER_WALK
            | MovementFlag::FALLING_SLOW
            | MovementFlag::FLYING
            | MovementFlag::CAN_FLY
            | MovementFlag::DISABLE_GRAVITY
            | MovementFlag::FALLING
            | MovementFlag::SPLINE_ELEVATION,
        step_up_start_elevation: 0.0,
        ..MovementInfo::default()
    };

    let removed = sanitize_movement_info_flags_represented_like_cpp(&session, &mut info);
    assert!(removed.contains(MovementFlag::FORWARD | MovementFlag::BACKWARD));
    assert!(removed.contains(MovementFlag::LEFT | MovementFlag::RIGHT));
    assert!(removed.contains(MovementFlag::ASCENDING | MovementFlag::DESCENDING));
    assert!(removed.contains(MovementFlag::HOVER));
    assert!(removed.contains(MovementFlag::WATER_WALK));
    assert!(removed.contains(MovementFlag::FALLING_SLOW));
    assert!(removed.contains(MovementFlag::FLYING | MovementFlag::CAN_FLY));
    assert!(removed.contains(MovementFlag::FALLING));
    assert!(removed.contains(MovementFlag::SPLINE_ELEVATION));
    assert_eq!(info.flags, MovementFlag::DISABLE_GRAVITY);
}

#[tokio::test]
async fn handle_movement_rejects_guid_mismatch_without_state_or_broadcast_like_cpp() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    let spoofed_guid = ObjectGuid::create_player(1, 99);
    let other_guid = ObjectGuid::create_player(1, 43);
    let original_position = wow_core::Position::new(1.0, 2.0, 3.0, 0.5);
    let registry = std::sync::Arc::new(crate::session::directory::PlayerRegistry::default());
    let (other_tx, other_rx) = flume::bounded(1);

    session.set_player_guid(Some(guid));
    set_player_pos(&mut session, original_position);
    set_player_move_flags(&mut session, MovementFlag::SWIMMING);
    session.set_player_registry(std::sync::Arc::clone(&registry));
    registry.register_or_replace(
        other_guid,
        broadcast_info(other_guid, other_tx),
        Default::default(),
    );

    let movement = MovementInfo {
        guid: spoofed_guid,
        flags: MovementFlag::FORWARD | MovementFlag::BACKWARD,
        position: wow_core::Position::new(10.0, 20.0, 30.0, 1.0),
        ..MovementInfo::default()
    };
    let mut inbound = wow_packet::WorldPacket::new_empty();
    inbound.write_uint16(ClientOpcodes::MoveHeartbeat as u16);
    movement.write(&mut inbound);
    inbound.read_uint16().expect("movement opcode");
    s12::handle_movement(&mut session, inbound).await;

    assert_eq!(session_player_pos(&session), Some(original_position));
    assert_eq!(player_move_flags(&session), MovementFlag::SWIMMING);
    assert!(other_rx.try_recv().is_err());
}

#[tokio::test]
async fn handle_movement_rejects_invalid_position_without_state_or_broadcast_like_cpp() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 43);
    let original_position = wow_core::Position::new(1.0, 2.0, 3.0, 0.5);
    let registry = std::sync::Arc::new(crate::session::directory::PlayerRegistry::default());
    let (other_tx, other_rx) = flume::bounded(1);

    session.set_player_guid(Some(guid));
    set_player_pos(&mut session, original_position);
    set_player_move_flags(&mut session, MovementFlag::SWIMMING);
    session.set_player_registry(std::sync::Arc::clone(&registry));
    registry.register_or_replace(
        other_guid,
        broadcast_info(other_guid, other_tx),
        Default::default(),
    );

    let movement = MovementInfo {
        guid,
        flags: MovementFlag::HOVER | MovementFlag::WATER_WALK,
        position: wow_core::Position::new(f32::NAN, 20.0, 30.0, 1.0),
        ..MovementInfo::default()
    };
    let mut inbound = wow_packet::WorldPacket::new_empty();
    inbound.write_uint16(ClientOpcodes::MoveHeartbeat as u16);
    movement.write(&mut inbound);
    inbound.read_uint16().expect("movement opcode");
    s12::handle_movement(&mut session, inbound).await;

    assert_eq!(session_player_pos(&session), Some(original_position));
    assert_eq!(player_move_flags(&session), MovementFlag::SWIMMING);
    assert!(other_rx.try_recv().is_err());
}

#[test]
fn movement_ack_validation_sanitizes_status_flags_like_cpp() {
    let mut session = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    session.set_player_guid(Some(guid));
    let mut ack = wow_packet::packets::movement::MovementAck {
        status: MovementInfo {
            guid,
            flags: MovementFlag::HOVER | MovementFlag::WATER_WALK,
            position: wow_core::Position::new(10.0, 20.0, 30.0, 1.5),
            ..MovementInfo::default()
        },
        ack_index: 12,
    };

    assert!(record_validated_movement_ack_like_cpp(
        &mut session,
        ClientOpcodes::MoveHoverAck,
        &mut ack,
        None
    ));
    assert!(ack.status.flags.is_empty());
    assert!(movement_ack_events(&session)[0].accepted);
}

#[test]
fn move_set_vehicle_rec_ack_only_sanitizes_status_like_cpp() {
    let mut session = make_session();
    let mut ack = wow_packet::packets::movement::MovementAck {
        status: MovementInfo {
            guid: ObjectGuid::create_player(1, 77),
            flags: MovementFlag::HOVER | MovementFlag::WATER_WALK,
            position: wow_core::Position::new(f32::NAN, 20.0, 30.0, 1.5),
            ..MovementInfo::default()
        },
        ack_index: 77,
    };

    apply_move_set_vehicle_rec_id_ack_like_cpp(&mut session, &mut ack);

    assert!(
        ack.status.flags.is_empty(),
        "C++ Player::ValidateMovementInfo strips invalid flags for this ACK"
    );
    assert!(
        movement_ack_events(&session).is_empty(),
        "C++ HandleMoveSetVehicleRecAck does not run the generic movement ACK path"
    );
}
