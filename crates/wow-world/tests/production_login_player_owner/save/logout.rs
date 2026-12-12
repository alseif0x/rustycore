//! Explicit logout must not undo save quarantine by publishing character-select readiness.
//! Controlled persistence, partial production login; not a DB/client logout capture.
use super::*;

#[tokio::test]
async fn production_disconnect_reports_incomplete_native_work_before_persistence() {
    let (mut session, port, _output, _receiver) = hydrate(true, true, true).await;
    let guid = ObjectGuid::create_player(1, 42);
    {
        let mut owner = port.manager.lock().unwrap();
        let player = owner
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        player.teleport_state_mut_like_cpp().post_add =
            Some(wow_entities::PlayerWorldportPostAddLikeCpp {
                map_id: 1, // Does not match this incarnation's actual map.
                position: player.unit().world().position(),
                phase: wow_entities::PlayerWorldportPostAddPhaseLikeCpp::ZoneApplied,
            });
    }
    // No save probe: the port panics on unexpected persistence/offline calls.
    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    assert_eq!(
        session
            .finalize_session_with_generator_like_cpp(
                wow_world::FinalizationMode::Disconnect,
                &generator
            )
            .await
            .outcome(wow_world::FinalizationStep::NativeTransfer),
        wow_world::FinalizationOutcome::Unavailable
    );
    assert_eq!(session.player_guid(), Some(guid));
    assert_eq!(session.state(), SessionState::Disconnecting);
}

#[tokio::test]
async fn production_disconnect_reports_unavailable_save_without_retiring_owner() {
    let (mut session, port, _output, _receiver) = hydrate(true, true, true).await;
    session.kick("controlled disconnect before unavailable projection");
    let guid = ObjectGuid::create_player(1, 42);
    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(vec![]),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    });
    *port.save_probe.lock().unwrap() = Some(probe.clone());
    {
        let mut owner = port.manager.lock().unwrap();
        let player = owner
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        player.teleport_state_mut_like_cpp().recovery =
            wow_entities::PlayerTransferRecovery::Terminal;
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(f32::NAN, 0.0, 0.0, 0.0));
    }
    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let report = session
        .finalize_session_with_generator_like_cpp(
            wow_world::FinalizationMode::Disconnect,
            &generator,
        )
        .await;
    assert_eq!(
        report.outcome(wow_world::FinalizationStep::CharacterSave),
        wow_world::FinalizationOutcome::Unavailable
    );
    assert_eq!(session.state(), SessionState::Disconnecting);
    assert_eq!(session.player_guid(), Some(guid));
    assert!(probe.requests.lock().unwrap().is_empty());
    assert!(
        port.manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .is_some()
    );
}

#[tokio::test]
async fn production_explicit_logout_completes_pending_transfer_before_save_and_retirement() {
    pending_far_disconnect(DisconnectDestination::Requested, true, true).await;
}

#[tokio::test]
async fn production_explicit_logout_terminal_recovery_leaves_one_source_save_to_disconnect() {
    pending_far_disconnect(DisconnectDestination::Rejected, true, false).await;
    pending_far_disconnect(DisconnectDestination::Rejected, true, true).await;
}

async fn exercise(outcome: PersistenceOutcomeLikeCpp, cancel: bool) {
    let (mut session, port, _output, receiver) = hydrate(true, true, true).await;
    let guid = ObjectGuid::create_player(1, 42);
    session.set_state(SessionState::LoggedIn);
    {
        let mut manager = port.manager.lock().unwrap();
        let player = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        // C++ instant logout (resting, `MiscHandler.cpp:244`): these cases
        // exercise `LogoutPlayer(true)`, not the 20 s countdown (#54).
        player.set_player_flag(0x20);
        player.teleport_state_mut_like_cpp().far_pending = true;
        assert_eq!(player.defer_save_if_transfer_pending_like_cpp(), Some(true));
        player.teleport_state_mut_like_cpp().far_pending = false;
    }
    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(vec![]),
        released: AtomicBool::new(!cancel),
        outcome: outcome.clone(),
    });
    *port.save_probe.lock().unwrap() = Some(probe.clone());
    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let creature_spawns = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();
    let resurrection_catalogs = wow_world_entities::ResurrectionOperationCatalogs {
        item_guid_generator: &generator,
        creature_spawns: &creature_spawns,
        graveyards: None,
    };
    let request = wow_packet::packets::misc::LogoutRequest { idle_logout: false };
    if cancel {
        use std::future::Future;
        let mut logout = Box::pin(wow_world_character::handle_logout_request_with_catalogs(
            &mut session,
            resurrection_catalogs,
            request,
        ));
        assert!(
            std::future::poll_fn(|cx| std::task::Poll::Ready(
                logout.as_mut().poll(cx).is_pending()
            ))
            .await
        );
        assert_eq!(probe.requests.lock().unwrap().len(), 1);
        drop(logout);
        session.kick("controlled explicit logout cancellation after save submission");
    } else {
        wow_world_character::handle_logout_request_with_catalogs(
            &mut session,
            resurrection_catalogs,
            request,
        )
        .await;
    }
    let quarantined = cancel || !matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. });
    assert_eq!(
        session.state(),
        if quarantined {
            SessionState::Disconnecting
        } else {
            SessionState::Authed
        }
    );
    let packets: Vec<_> = receiver
        .try_iter()
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    assert!(packets.contains(&(wow_constants::ServerOpcodes::LogoutResponse as u16)));
    assert_eq!(
        packets.contains(&(wow_constants::ServerOpcodes::LogoutComplete as u16)),
        !quarantined
    );
    assert_eq!(probe.requests.lock().unwrap().len(), 1);
    if quarantined {
        assert_eq!(session.player_guid(), Some(guid));
        let manager = port.manager.lock().unwrap();
        let player = manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .unwrap();
        assert!(player.has_deferred_player_save_like_cpp());
        drop(manager);
        session
            .finalize_session_with_generator_like_cpp(
                wow_world::FinalizationMode::Disconnect,
                &generator,
            )
            .await;
        assert_eq!(session.state(), SessionState::Disconnecting);
        assert_eq!(
            probe.requests.lock().unwrap().len(),
            1,
            "unknown save is not replayed by disconnect"
        );
    } else {
        assert!(session.player_guid().is_none());
        let manager = port.manager.lock().unwrap();
        assert!(
            manager
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(guid)
                .is_none()
        );
        drop(manager);
        assert_eq!(
            session
                .finalize_session_with_generator_like_cpp(
                    wow_world::FinalizationMode::Disconnect,
                    &generator
                )
                .await
                .disposition,
            wow_world::FinalizationDisposition::Complete,
        );
        assert_eq!(probe.requests.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn production_explicit_logout_does_not_restore_authed_after_unknown_commit() {
    exercise(
        PersistenceOutcomeLikeCpp::Unknown {
            reason: "lost COMMIT reply".into(),
        },
        false,
    )
    .await;
}

#[tokio::test]
async fn production_cancelled_explicit_logout_keeps_owner_and_does_not_replay_save() {
    exercise(PersistenceOutcomeLikeCpp::Applied { rows: 1 }, true).await;
}

#[tokio::test]
async fn production_explicit_logout_completes_applied_but_retains_known_rollback() {
    exercise(PersistenceOutcomeLikeCpp::Applied { rows: 1 }, false).await;
    exercise(
        PersistenceOutcomeLikeCpp::Failed {
            reason: "known rollback".into(),
        },
        false,
    )
    .await;
}

#[tokio::test]
async fn production_explicit_logout_rejects_unavailable_source_save_without_retiring_owner() {
    let (mut session, port, _output, receiver) = hydrate(true, true, true).await;
    let guid = ObjectGuid::create_player(1, 42);
    session.set_state(SessionState::LoggedIn);
    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(vec![]),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    });
    *port.save_probe.lock().unwrap() = Some(probe.clone());
    {
        let mut manager = port.manager.lock().unwrap();
        let player = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        // C++ instant logout (resting, `MiscHandler.cpp:244`): these cases
        // exercise `LogoutPlayer(true)`, not the 20 s countdown (#54).
        player.set_player_flag(0x20);
        player.teleport_state_mut_like_cpp().recovery =
            wow_entities::PlayerTransferRecovery::Terminal;
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(f32::NAN, 0.0, 0.0, 0.0));
    }
    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let creature_spawns = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();
    let resurrection_catalogs = wow_world_entities::ResurrectionOperationCatalogs {
        item_guid_generator: &generator,
        creature_spawns: &creature_spawns,
        graveyards: None,
    };
    wow_world_character::handle_logout_request_with_catalogs(
        &mut session,
        resurrection_catalogs,
        wow_packet::packets::misc::LogoutRequest { idle_logout: false },
    )
    .await;
    assert_eq!(session.state(), SessionState::Disconnecting);
    assert_eq!(session.player_guid(), Some(guid));
    assert!(probe.requests.lock().unwrap().is_empty());
    assert!(
        port.manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .is_some()
    );
    assert!(
        receiver
            .try_iter()
            .all(|bytes| u16::from_le_bytes([bytes[0], bytes[1]])
                != wow_constants::ServerOpcodes::LogoutComplete as u16)
    );
}

#[tokio::test]
async fn production_disconnect_resets_player_logout_for_next_login() {
    let (mut session, port, _output, _receiver) = hydrate(true, true, true).await;
    session.set_state(SessionState::LoggedIn);
    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(vec![]),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    });
    *port.save_probe.lock().unwrap() = Some(probe);
    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let report = session
        .finalize_session_with_generator_like_cpp(
            wow_world::FinalizationMode::Disconnect,
            &generator,
        )
        .await;
    assert_eq!(
        report.disposition,
        wow_world::FinalizationDisposition::Complete
    );
    assert!(
        !wow_world_entities::PlayerTeleportHostLikeCpp::player_logout_like_cpp(&session),
        "C++ LogoutPlayer clears m_playerLogout after every disconnect, allowing the next login to emit MoveTeleport"
    );
}

#[tokio::test]
async fn production_object_update_failed_for_self_completes_logout_player_like_cpp() {
    let (mut session, port, _output, receiver) = hydrate(true, true, true).await;
    let guid = session.player_guid().expect("hydrated player guid");
    session.set_state(SessionState::LoggedIn);
    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(vec![]),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    });
    *port.save_probe.lock().unwrap() = Some(probe.clone());

    let catalogs = wow_world::session::SessionHandlerCatalogsLikeCpp::default();
    let entry = wow_world::session::registry::registered_handler_entries_like_cpp()
        .find(|e| e.opcode == wow_constants::ClientOpcodes::ObjectUpdateFailed)
        .expect("ObjectUpdateFailed registered");
    let mut pkt = wow_packet::WorldPacket::new_empty();
    pkt.write_packed_guid(&guid);

    (entry.handler)(
        &mut session,
        &catalogs,
        wow_packet::WorldPacket::from_bytes(pkt.data()),
    )
    .await;

    let report = session
        .finalization_report_like_cpp()
        .expect("self ObjectUpdateFailed must complete LogoutPlayer(true)");
    assert_eq!(report.mode, wow_world::FinalizationMode::CharacterSelection);
    assert_eq!(
        report.disposition,
        wow_world::FinalizationDisposition::Complete
    );
    assert_eq!(probe.requests.lock().unwrap().len(), 1);
    assert_eq!(session.player_guid(), None);
    assert!(
        port.manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .is_none(),
        "LogoutPlayer(true) must remove the player from the canonical map"
    );
    assert!(
        !wow_world_entities::PlayerTeleportHostLikeCpp::player_logout_like_cpp(&session),
        "LogoutPlayer(true) clears m_playerLogout upon completion"
    );
    let opcodes: Vec<u16> = receiver
        .try_iter()
        .filter_map(|bytes| (bytes.len() >= 2).then(|| u16::from_le_bytes([bytes[0], bytes[1]])))
        .collect();
    assert!(
        opcodes.contains(&(wow_constants::ServerOpcodes::LogoutComplete as u16)),
        "expected SMSG_LOGOUT_COMPLETE, got {opcodes:#x?}"
    );
    assert!(
        !opcodes.contains(&(wow_constants::ServerOpcodes::LogoutResponse as u16)),
        "ObjectUpdateFailed calls LogoutPlayer(true) directly without SMSG_LOGOUT_RESPONSE"
    );
}
