//! Session-free `PlayerRegistry` ownership/incarnation tests moved from `wow-world` (#1441 T1).

use std::sync::{Arc, atomic::Ordering};

use wow_core::{ObjectGuid, Position};

use crate::player_directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use crate::session::mailbox::{KickLikeCppCommand, SessionCommand};

fn broadcast_info(
    guid: ObjectGuid,
    send_tx: flume::Sender<Vec<u8>>,
) -> PlayerSessionRegistrationLikeCpp {
    let (command_tx, _command_rx) = flume::bounded(1);
    broadcast_info_with_command(guid, send_tx, command_tx)
}

fn broadcast_info_with_command(
    guid: ObjectGuid,
    send_tx: flume::Sender<Vec<u8>>,
    command_tx: flume::Sender<SessionCommand>,
) -> PlayerSessionRegistrationLikeCpp {
    PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new(
            format!("Player{}", guid.counter()),
            guid.counter() as u32,
            0,
            1,
            1,
            0,
            2,
        ),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: 0,
            instance_id: 0,
            position: Position::ZERO,
            is_in_world: true,
            level: 1,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: send_tx.clone(),
        send_tx,
        command_tx,
        session_phase_tx: detached_session_phase_rail_like_cpp(),
        durable_creature_runtime_commands_like_cpp: Default::default(),
        client_visible_guids_like_cpp: Default::default(),
        client_visible_transports_like_cpp: Default::default(),
        advanced_combat_logging_enabled_like_cpp: Default::default(),
        visibility_refresh_pending_like_cpp: Default::default(),
    }
}

#[test]
fn publishing_gameplay_state_cannot_detach_the_shared_session_handles_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let guid = ObjectGuid::create_player(1, 900);
    let (send_tx, _send_rx) = flume::bounded::<Vec<u8>>(4);
    let (command_tx, _command_rx) = flume::bounded::<SessionCommand>(4);
    let registration = broadcast_info_with_command(guid, send_tx, command_tx);
    let visibility = registration.client_visible_guids_like_cpp.clone();
    let refresh = Arc::clone(&registration.visibility_refresh_pending_like_cpp);
    registration
        .advanced_combat_logging_enabled_like_cpp
        .store(true, Ordering::Release);
    let registered = registry.register_or_replace(guid, registration, Default::default());

    let seen = ObjectGuid::create_player(1, 901);
    visibility.insert(seen);

    // The only thing a gameplay publish can replace is the projection.
    assert!(registry.fixture_update(guid, |placement| placement.level = 80));
    assert_eq!(
        registry.group_presence(guid).expect("registered").level,
        80,
        "the projection still carries published gameplay state"
    );

    let recipient = registry.runtime_recipient(guid).expect("registered");
    assert_eq!(recipient.map_id, 0);
    assert!(
        recipient.committed_visibility.contains(&seen),
        "the live visibility handle survives a gameplay publish"
    );
    assert!(
        recipient.advanced_combat_logging,
        "the receiver preference is resolved from the session handle"
    );

    recipient.committed_visibility.remove(&seen);
    assert!(
        !visibility.contains(&seen),
        "resolving against the directory reaches the session's own set"
    );

    registry
        .request_current_visibility_refresh(registered, 0, 0)
        .expect("a current registration accepts a refresh");
    assert!(
        refresh.load(Ordering::Acquire),
        "the retained notify bit is the session's own handle"
    );
}

#[test]
fn player_registry_replacement_rejects_stale_lookup_and_unregister() {
    let registry = PlayerRegistry::new();
    let guid = ObjectGuid::create_player(1, 70_001);
    let (first_send_tx, _first_send_rx) = flume::bounded(1);
    let first = registry.register_or_replace(
        guid,
        broadcast_info(guid, first_send_tx),
        Default::default(),
    );
    let (second_send_tx, _second_send_rx) = flume::bounded(1);
    let second = registry.register_or_replace(
        guid,
        broadcast_info(guid, second_send_tx),
        Default::default(),
    );

    assert_ne!(first.generation(), second.generation());
    assert!(registry.lookup_current(first).is_none());
    assert!(registry.lookup_current(second).is_some());
    assert!(!registry.unregister(first));
    assert!(registry.lookup_current(second).is_some());
    assert!(registry.unregister(second));
    assert!(registry.control_address(guid).is_none());
}

#[test]
fn player_registry_control_address_keeps_incarnation_channel_identity() {
    let registry = PlayerRegistry::new();
    let guid = ObjectGuid::create_player(1, 70_002);
    let (send_tx, _send_rx) = flume::bounded(1);
    let (first_command_tx, first_command_rx) = flume::bounded(1);
    let first = registry.register_or_replace(
        guid,
        broadcast_info_with_command(guid, send_tx.clone(), first_command_tx),
        Default::default(),
    );
    let first_address = registry.control_address(guid).expect("first address");

    let (second_command_tx, second_command_rx) = flume::bounded(1);
    let second = registry.register_or_replace(
        guid,
        broadcast_info_with_command(guid, send_tx, second_command_tx),
        Default::default(),
    );
    let second_address = registry.control_address(guid).expect("second address");

    assert_eq!(first_address.registration(), first);
    assert_eq!(second_address.registration(), second);
    first_address
        .try_send(SessionCommand::KickLikeCpp(KickLikeCppCommand {
            reason: "old incarnation".to_string(),
        }))
        .expect("old channel remains independently addressable");
    assert!(first_command_rx.try_recv().is_ok());
    assert!(second_command_rx.try_recv().is_err());
}

#[test]
fn player_registry_stale_channel_cannot_unregister_replacement() {
    let registry = PlayerRegistry::new();
    let guid = ObjectGuid::create_player(1, 70_004);
    let (send_tx, _send_rx) = flume::bounded(1);
    let (first_command_tx, _first_command_rx) = flume::bounded(1);
    registry.register_or_replace(
        guid,
        broadcast_info_with_command(guid, send_tx.clone(), first_command_tx.clone()),
        Default::default(),
    );

    let (second_command_tx, _second_command_rx) = flume::bounded(1);
    let second = registry.register_or_replace(
        guid,
        broadcast_info_with_command(guid, send_tx, second_command_tx.clone()),
        Default::default(),
    );

    assert!(!registry.unregister_control_channel(guid, &first_command_tx));
    assert!(registry.lookup_current(second).is_some());
    assert!(registry.unregister_control_channel(guid, &second_command_tx));
    assert!(registry.control_address(guid).is_none());
}

#[test]
fn player_registry_replacement_wins_unregister_race() {
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, 70_003);
    let (first_send_tx, _first_send_rx) = flume::bounded(1);
    let first = registry.register_or_replace(
        guid,
        broadcast_info(guid, first_send_tx),
        Default::default(),
    );
    let barrier = Arc::new(std::sync::Barrier::new(3));

    let unregister_registry = Arc::clone(&registry);
    let unregister_barrier = Arc::clone(&barrier);
    let unregister = std::thread::spawn(move || {
        unregister_barrier.wait();
        unregister_registry.unregister(first)
    });

    let replacement_registry = Arc::clone(&registry);
    let replacement_barrier = Arc::clone(&barrier);
    let replacement = std::thread::spawn(move || {
        let (send_tx, _send_rx) = flume::bounded(1);
        replacement_barrier.wait();
        replacement_registry.register_or_replace(
            guid,
            broadcast_info(guid, send_tx),
            Default::default(),
        )
    });

    barrier.wait();
    let _old_was_removed_first = unregister.join().expect("unregister thread");
    let current = replacement.join().expect("replacement thread");

    assert!(registry.lookup_current(current).is_some());
    assert_eq!(
        registry.control_address(guid).unwrap().registration(),
        current
    );
}

#[test]
fn loot_directory_delivery_rejects_replaced_session_generation_like_cpp() {
    let guid = ObjectGuid::create_player(1, 91);
    let registry = PlayerRegistry::new();
    let (first_tx, first_rx) = flume::bounded(2);
    registry.register_or_replace(guid, broadcast_info(guid, first_tx), Default::default());
    let stale = registry
        .loot_presence(guid)
        .expect("first connected loot recipient");

    let (replacement_tx, replacement_rx) = flume::bounded(2);
    registry.register_or_replace(
        guid,
        broadcast_info(guid, replacement_tx),
        Default::default(),
    );

    assert_eq!(
        registry.send_current_packet(stale.registration, vec![0xAA]),
        Err(crate::player_directory::PlayerDirectorySendError::StaleRegistration)
    );
    assert!(first_rx.try_recv().is_err());
    assert!(replacement_rx.try_recv().is_err());

    let current = registry
        .loot_presence(guid)
        .expect("replacement loot recipient");
    registry
        .send_current_packet(current.registration, vec![0xBB])
        .expect("current generation receives its packet");
    assert_eq!(replacement_rx.try_recv().unwrap(), vec![0xBB]);
}

#[test]
fn movement_directory_rejects_replaced_recipient_generation_like_cpp() {
    let source_guid = ObjectGuid::create_player(1, 44);
    let recipient_guid = ObjectGuid::create_player(1, 45);
    let registry = PlayerRegistry::default();
    let (old_send_tx, _old_send_rx) = flume::bounded(1);
    let (old_command_tx, old_command_rx) = flume::bounded(1);
    registry.register_or_replace(
        recipient_guid,
        broadcast_info_with_command(recipient_guid, old_send_tx, old_command_tx),
        Default::default(),
    );
    let recipients = registry.movement_recipients_within_range(
        source_guid,
        0,
        0,
        Position::ZERO,
        wow_entities::VISIBILITY_RADIUS_LIKE_CPP,
    );
    let [stale] = recipients.as_slice() else {
        panic!("expected the first recipient generation");
    };
    let stale = *stale;

    let (replacement_send_tx, _replacement_send_rx) = flume::bounded(1);
    let (replacement_command_tx, replacement_command_rx) = flume::bounded(1);
    registry.register_or_replace(
        recipient_guid,
        broadcast_info_with_command(recipient_guid, replacement_send_tx, replacement_command_tx),
        Default::default(),
    );

    let result = registry.try_send_current_command(
        stale,
        SessionCommand::RefreshVisibleGameobjectsOrSpellClicksLikeCpp,
    );
    assert_eq!(
        result,
        Err(crate::player_directory::PlayerDirectorySendError::StaleRegistration)
    );
    assert!(old_command_rx.try_recv().is_err());
    assert!(replacement_command_rx.try_recv().is_err());
}

#[test]
fn looted_corpse_decay_uses_cpp_rate_and_ignore_flag() {
    use crate::session::looted_corpse_decay_secs_like_cpp;

    assert_eq!(
        looted_corpse_decay_secs_like_cpp(false, 120, false, 0.5),
        60
    );
    assert_eq!(
        looted_corpse_decay_secs_like_cpp(false, 120, true, 0.5),
        120
    );
    assert_eq!(
        looted_corpse_decay_secs_like_cpp(false, 120, false, -1.0),
        0
    );
    assert_eq!(looted_corpse_decay_secs_like_cpp(true, 120, false, 0.5), 0);
}
