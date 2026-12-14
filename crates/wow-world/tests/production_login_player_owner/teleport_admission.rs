//! Player::TeleportTo validates all destination coordinates before side effects
//! (Player.cpp:1237-1244; GridDefines.h:231-248), unlike the lower Map cell check.
use super::*;
use wow_world_core::session::map_admission::{
    PlayerGridLoadOutcomeLikeCpp, PlayerGridLoadResolverLikeCpp,
};

/// Production `CMSG_SUSPEND_TOKEN_RESPONSE` path: since #1263 F5 the body lives
/// in the application travel owner, so the only production entry is the
/// registered packet handler (no `WorldSession` method remains).
async fn dispatch_suspend_token_response(session: &mut WorldSession) {
    let entry = wow_world::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == wow_constants::ClientOpcodes::SuspendTokenResponse)
        .expect("SuspendTokenResponse registration");
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, wow_packet::WorldPacket::new_empty()).await;
}

fn available_player_grid_loader_like_cpp() -> PlayerGridLoadResolverLikeCpp {
    Arc::new(|_, _, _| PlayerGridLoadOutcomeLikeCpp::default())
}

#[tokio::test]
async fn production_worldport_prepares_destination_grid_before_visibility() {
    // Login deliberately stopped before complete trait hydration. The controlled
    // port panics on unexpected auxiliary queries: worldport must not reload it.
    // Use capacity >= 64 because #1551 replays SendInitialPacketsBeforeAddToMap
    // before SendInitSelf on WorldPortResponse.
    let (mut session, port, _, receiver) = hydrate_with_send_capacity(true, true, true, 64).await;
    assert!(
        !port
            .manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(ObjectGuid::create_player(1, 42))
            .unwrap()
            .gameplay_state()
            .spells
            .trait_config_rows_complete_like_cpp()
    );
    session.set_map_store(Arc::new(MapStore::from_entries([0, 1].map(|id| {
        MapEntry {
            id,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }
    }))));
    session.set_state(SessionState::LoggedIn);
    session
        .teleport_to(1, Position::new(7.0, 8.0, 9.0, 0.5))
        .await;
    while receiver.try_recv().is_ok() {}
    let catalogs = CreatureSpawnCatalogsLikeCpp {
        difficulty: Arc::new(CreatureDifficultyStoreLikeCpp::default()),
        base_stats: Arc::new(CreatureBaseStatsStoreLikeCpp::default()),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        addons: Arc::new(CreatureAddonStoreLikeCpp::default()),
        equipment: Arc::new(CreatureEquipmentStoreLikeCpp::default()),
        power_types: Arc::new(PowerTypeStore::from_entries([])),
        localized_names: Arc::new(Default::default()),
    };
    let destination = Position::new(7.0, 8.0, 9.0, 0.5);
    let grid_loads = Arc::new(std::sync::Mutex::new(Vec::new()));
    let observed_grid_loads = Arc::clone(&grid_loads);
    let manager = Arc::clone(&port.manager);
    let mut handler_catalogs = SessionHandlerCatalogsLikeCpp::default();
    handler_catalogs.creature_spawns = Arc::new(catalogs);
    handler_catalogs.player_grid_loader = Arc::new(move |map_id, instance_id, position| {
        assert_eq!(map_id, 1);
        assert_eq!(instance_id, Some(0));
        assert_eq!(position, destination);
        let maps = manager.lock().unwrap();
        let admitted = maps.find_map(1, 0).expect("admitted destination");
        assert!(
            admitted
                .map()
                .get_typed_player(ObjectGuid::create_player(1, 42))
                .is_none()
        );
        observed_grid_loads
            .lock()
            .unwrap()
            .push((map_id, instance_id, position));
        PlayerGridLoadOutcomeLikeCpp::default()
    });
    let entry = wow_world::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == wow_constants::ClientOpcodes::WorldPortResponse)
        .expect("WorldPortResponse registration");
    (entry.handler)(
        &mut session,
        &handler_catalogs,
        wow_packet::WorldPacket::new_empty(),
    )
    .await;
    assert_eq!(
        *grid_loads.lock().unwrap(),
        vec![(1, Some(0), destination)],
        "the admitted destination grid is prepared exactly once before visibility publication"
    );
    assert_eq!(session.state(), SessionState::Disconnecting);
    assert!(receiver.try_iter().all(|bytes| {
        u16::from_le_bytes([bytes[0], bytes[1]])
            != wow_constants::ServerOpcodes::UpdateObject as u16
    }));
    assert!(
        port.manager
            .lock()
            .unwrap()
            .find_map(1, 0)
            .unwrap()
            .map()
            .get_typed_player(ObjectGuid::create_player(1, 42))
            .is_some()
    );
}

#[tokio::test]
async fn production_rejected_worldport_recovers_once_then_saves_retained_source() {
    let (mut session, port, _, receiver) = hydrate(true, true, true).await;
    port.manager
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(ObjectGuid::create_player(1, 42))
        .unwrap()
        .gameplay_state_mut()
        .homebind
        .as_mut()
        .unwrap()
        .position = Position::new(100.0, 200.0, 300.0, 0.0);
    let maps = |ids: Vec<u32>| {
        Arc::new(MapStore::from_entries(ids.into_iter().map(|id| MapEntry {
            id,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        })))
    };
    session.set_map_store(maps(vec![0, 1]));
    session.set_state(SessionState::LoggedIn);
    session
        .teleport_to(1, Position::new(7.0, 8.0, 9.0, 0.5))
        .await;
    while receiver.try_recv().is_ok() {}
    // Admission can change in transit. The ACK must not treat a missing
    // destination as successful entry, run initialization or consume transfer.
    session.set_map_store(maps(vec![0]));
    let catalogs = CreatureSpawnCatalogsLikeCpp {
        difficulty: Arc::new(CreatureDifficultyStoreLikeCpp::default()),
        base_stats: Arc::new(CreatureBaseStatsStoreLikeCpp::default()),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        addons: Arc::new(CreatureAddonStoreLikeCpp::default()),
        equipment: Arc::new(CreatureEquipmentStoreLikeCpp::default()),
        power_types: Arc::new(PowerTypeStore::from_entries([])),
        localized_names: Arc::new(Default::default()),
    };
    let player_grid_loader: PlayerGridLoadResolverLikeCpp =
        Arc::new(|_, _, _| panic!("rejected destination must not load a spawn grid"));
    session
        .handle_world_port_response_with_catalogs_like_cpp(
            &catalogs,
            &player_grid_loader,
            &trait_tree::TraitNodeEntryStore::from_entries([]),
            &wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1),
            wow_packet::WorldPacket::new_empty(),
        )
        .await;
    assert_eq!(session.state(), SessionState::Transfer);
    assert_eq!(
        receiver
            .try_iter()
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
            .collect::<Vec<_>>(),
        vec![
            wow_constants::ServerOpcodes::CancelCombat as u16,
            wow_constants::ServerOpcodes::TransferPending as u16,
            wow_constants::ServerOpcodes::SuspendToken as u16,
        ]
    );
    assert!(port.manager.try_lock().unwrap().find_map(1, 0).is_none());
    session
        .handle_world_port_response_with_catalogs_like_cpp(
            &catalogs,
            &available_player_grid_loader_like_cpp(),
            &trait_tree::TraitNodeEntryStore::from_entries([]),
            &wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1),
            wow_packet::WorldPacket::new_empty(),
        )
        .await;
    assert!(
        receiver.is_empty(),
        "an old ACK cannot complete the new recovery before NewWorld"
    );
    assert_eq!(session.state(), SessionState::Transfer);
    dispatch_suspend_token_response(&mut session).await;
    let bytes = receiver
        .try_recv()
        .expect("failed admission retains pending transfer");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::NewWorld as u16
    );
    assert!(receiver.is_empty());
    let grid_attempted = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&grid_attempted);
    let unavailable_grid: PlayerGridLoadResolverLikeCpp = Arc::new(move |map, instance, pos| {
        assert_eq!((map, instance), (0, Some(0)));
        assert_eq!(pos, Position::new(100.0, 200.0, 300.0, 0.0));
        assert!(!observed.swap(true, Ordering::SeqCst));
        PlayerGridLoadOutcomeLikeCpp {
            map_unavailable: true,
            ..Default::default()
        }
    });
    for _ in 0..2 {
        session
            .handle_world_port_response_with_catalogs_like_cpp(
                &catalogs,
                &unavailable_grid,
                &trait_tree::TraitNodeEntryStore::from_entries([]),
                &wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1),
                wow_packet::WorldPacket::new_empty(),
            )
            .await;
        assert_eq!(session.state(), SessionState::Disconnecting);
        assert!(
            receiver.is_empty(),
            "terminal rejection cannot start another handshake"
        );
    }
    assert!(grid_attempted.load(Ordering::SeqCst));
    dispatch_suspend_token_response(&mut session).await;
    assert!(receiver.is_empty());
    save::assert_terminal_source_save(&mut session, &port).await;
}

#[tokio::test]
async fn production_detached_return_to_source_requires_world_entry_handshake() {
    let (mut session, port, _, receiver) = hydrate(true, true, true).await;
    session.set_map_store(Arc::new(MapStore::from_entries([0, 1].map(|id| {
        MapEntry {
            id,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }
    }))));
    session.set_state(SessionState::LoggedIn);
    session
        .teleport_to(1, Position::new(7.0, 8.0, 9.0, 0.5))
        .await;
    while receiver.try_recv().is_ok() {}

    // Rejected recovery inputs must not emit a second transfer or lose the
    // pending far transfer while the Player remains detached.
    session
        .teleport_to(0, Position::new(f32::NAN, 2.0, 3.0, 0.5))
        .await;
    assert!(receiver.is_empty());
    assert_eq!(session.state(), SessionState::Transfer);

    // The failed destination has not been bound: homebind can share the old
    // map ID even though Player is detached. A near ACK cannot add it back.
    session
        .teleport_to(0, Position::new(1.0, 2.0, 3.0, 0.5))
        .await;
    let opcodes: Vec<_> = receiver
        .try_iter()
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    assert_eq!(
        opcodes,
        vec![
            wow_constants::ServerOpcodes::CancelCombat as u16,
            wow_constants::ServerOpcodes::TransferPending as u16,
            wow_constants::ServerOpcodes::SuspendToken as u16,
        ]
    );
    assert_eq!(session.state(), SessionState::Transfer);
    assert_eq!(
        port.manager
            .try_lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .player_count(),
        0
    );
    dispatch_suspend_token_response(&mut session).await;
    let bytes = receiver
        .try_recv()
        .expect("retained Player answers recovery suspend ACK");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::NewWorld as u16
    );
    assert!(receiver.is_empty());
}

#[tokio::test]
async fn production_far_transfer_retains_owner_until_suspend_ack() {
    let (mut session, port, _, receiver) = hydrate(true, true, true).await;
    session.set_map_store(Arc::new(MapStore::from_entries([0, 1].map(|id| {
        MapEntry {
            id,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }
    }))));
    session.set_state(SessionState::LoggedIn);
    session
        .teleport_to(1, Position::new(7.0, 8.0, 9.0, 0.5))
        .await;
    assert_eq!(session.state(), SessionState::Transfer);
    assert!(
        port.manager
            .try_lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(ObjectGuid::create_player(1, 42))
            .is_none()
    );
    while receiver.try_recv().is_ok() {}
    // This public production path reads far_pending through the retained owner.
    // Dropping the detached Player would suppress NewWorld and strand the client.
    dispatch_suspend_token_response(&mut session).await;
    let bytes = receiver
        .try_recv()
        .expect("retained Player answers suspend ACK");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::NewWorld as u16
    );
    assert!(receiver.is_empty());
}

#[tokio::test]
async fn production_teleport_accepts_cpp_coordinate_limits_and_finite_orientation() {
    let limit = Position::MAP_HALFSIZE_LIKE_CPP - 0.5;
    for sign in [-1.0, 1.0] {
        let (mut session, port, _, receiver) = hydrate(true, true, true).await;
        let destination = Position::new(sign * limit, -sign * limit, sign * limit, sign * 100.0);
        session.teleport_to(0, destination).await;
        assert!(
            !receiver.is_empty(),
            "valid boundary must start the near transfer"
        );
        let manager = port.manager.try_lock().unwrap();
        let player = manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(ObjectGuid::create_player(1, 42))
            .unwrap();
        assert!(player.teleport_state_like_cpp().near_pending);
        assert_eq!(
            player.teleport_state_like_cpp().near_destination,
            Some((0, destination))
        );
        assert_ne!(player.unit().world().position(), destination);
    }
}

#[tokio::test]
async fn production_invalid_teleport_preserves_owner_and_existing_transfer() {
    let (mut session, port, _, receiver) = hydrate(true, true, true).await;
    session.set_map_store(Arc::new(MapStore::from_entries([0, 1].map(|id| {
        MapEntry {
            id,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }
    }))));
    session.set_state(SessionState::LoggedIn);
    let guid = ObjectGuid::create_player(1, 42);
    let original = {
        let mut manager = port.manager.lock().unwrap();
        let player = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        let teleport = player.teleport_state_mut_like_cpp();
        teleport.near_pending = true;
        teleport.near_destination = Some((0, Position::new(4.0, 5.0, 6.0, 0.5)));
        (
            player.unit().world().position(),
            player.teleport_state_like_cpp().clone(),
        )
    };
    assert!(receiver.is_empty());
    for missing_map in [42, 65_536, u32::MAX] {
        session
            .teleport_to(missing_map, Position::new(1.0, 2.0, 3.0, 0.0))
            .await;
        assert!(
            receiver.is_empty(),
            "map lookup must use the complete u32 ID"
        );
        assert_eq!(session.state(), SessionState::LoggedIn);
    }
    for map_id in [0, 1] {
        for (x, y, z, orientation) in [
            (1.0, 2.0, f32::INFINITY, 0.0),
            (1.0, 2.0, 3.0, f32::NAN),
            (1.0, 2.0, 100_000.0, 0.0),
            (f32::NAN, 2.0, 3.0, 0.0),
            (1.0, -100_000.0, 3.0, 0.0),
        ] {
            session
                .teleport_to(
                    map_id,
                    Position {
                        x,
                        y,
                        z,
                        orientation,
                    },
                )
                .await;
            assert_eq!(session.state(), SessionState::LoggedIn);
            assert!(
                receiver.is_empty(),
                "invalid destination must not emit transfer packets"
            );
            let manager = port.manager.try_lock().unwrap();
            let player = manager
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(guid)
                .expect("invalid destination must not detach Player");
            assert_eq!(player.unit().world().position(), original.0);
            assert_eq!(player.teleport_state_like_cpp(), &original.1);
        }
    }
}
