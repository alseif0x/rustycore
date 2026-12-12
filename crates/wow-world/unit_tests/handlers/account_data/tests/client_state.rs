// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World-composition client_state tests (standalone lifecycle client-state
//! handler tests live in `wow-world-lifecycle/unit_tests/client_state_tests.rs`).

use super::*;
use crate::handlers::test_support::session_helpers::{player_currencies, set_player_currencies};

#[tokio::test]
async fn set_currency_flags_updates_existing_currency_and_sends_setup_like_cpp() {
    let (mut session, send_rx) = make_session();
    session.set_currency_types_store(Arc::new(wow_data::CurrencyTypesStore::from_entries([
        wow_data::CurrencyTypesEntry {
            max_qty: 200,
            max_earnable_per_week: 50,
            flags: wow_constants::CurrencyTypesFlags::TRACK_QUANTITY,
            flags_b: wow_constants::CurrencyTypesFlagsB::USE_TOTAL_EARNED_FOR_EARNED,
            ..currency_entry(395)
        },
    ])));
    set_player_currencies(
        &mut session,
        HashMap::from([(
            395,
            crate::session::PlayerCurrency {
                state: crate::session::PlayerCurrencyState::Unchanged,
                quantity: 123,
                weekly_quantity: 20,
                tracked_quantity: 7,
                increased_cap_quantity: 0,
                earned_quantity: 300,
                flags: 0,
            },
        )]),
    );

    let mut request = WorldPacket::new_empty();
    request.write_uint32(395);
    request.write_uint8(0x1f);
    request.reset_read();
    session.handle_set_currency_flags(request).await;

    let currencies = player_currencies(&session).unwrap();
    let currency = currencies.get(&395).unwrap();
    assert_eq!(currency.flags, 0x1f);
    assert_eq!(currency.state, crate::session::PlayerCurrencyState::Changed);

    let sent = send_rx.try_recv().expect("SMSG_SETUP_CURRENCY");
    let mut setup = WorldPacket::from_bytes(&sent);
    assert_eq!(setup.server_opcode(), Some(ServerOpcodes::SetupCurrency));
    setup.skip_opcode();
    assert_eq!(setup.read_uint32().unwrap(), 1);
    assert_eq!(setup.read_int32().unwrap(), 395);
    assert_eq!(setup.read_int32().unwrap(), 123);
    assert!(setup.read_bit().unwrap());
    assert!(setup.read_bit().unwrap());
    assert!(setup.read_bit().unwrap());
    assert!(setup.read_bit().unwrap());
    assert!(setup.read_bit().unwrap());
    assert!(!setup.read_bit().unwrap());
    assert!(!setup.read_bit().unwrap());
    assert_eq!(setup.read_bits(5).unwrap(), 0x0c);
    assert_eq!(setup.read_uint32().unwrap(), 20);
    assert_eq!(setup.read_uint32().unwrap(), 50);
    assert_eq!(setup.read_uint32().unwrap(), 7);
    assert_eq!(setup.read_int32().unwrap(), 200);
    assert_eq!(setup.read_int32().unwrap(), 300);
}

#[tokio::test]
async fn set_currency_flags_missing_player_currency_still_replays_like_cpp() {
    let (mut session, send_rx) = make_session();
    session.set_currency_types_store(Arc::new(wow_data::CurrencyTypesStore::from_entries([
        currency_entry(395),
    ])));

    let mut request = WorldPacket::new_empty();
    request.write_uint32(395);
    request.write_uint8(0x1f);
    request.reset_read();
    session.handle_set_currency_flags(request).await;

    assert!(player_currencies(&session).unwrap().get(&395).is_none());
    let sent = send_rx.try_recv().expect("C++ still calls SendCurrencies");
    assert_eq!(
        WorldPacket::from_bytes(&sent).server_opcode(),
        Some(ServerOpcodes::SetupCurrency)
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn set_currency_flags_short_packet_does_not_send_like_cpp() {
    let (mut session, send_rx) = make_session();

    session
        .handle_set_currency_flags(WorldPacket::from_bytes(&[0x01, 0x00]))
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn next_cinematic_camera_advances_active_camera_like_cpp() {
    let (mut session, send_rx) = make_session();

    session
        .handle_next_cinematic_camera(WorldPacket::new_empty())
        .await;
    assert!(
        session
            .represented_cinematic_next_camera_events_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    session.set_cinematic_sequences_store(Arc::new(
        wow_data::CinematicSequencesStore::from_entries([wow_data::CinematicSequencesEntry {
            id: 444,
            sound_id: 0,
            camera: [11, 22, 0, 33, 0, 0, 0, 0],
        }]),
    ));
    assert!(
        wow_world_entities::use_represented_gameobject_camera_like_cpp(
            &mut session,
            ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 8),
            ObjectGuid::create_player(1, 99),
            wow_entities::CameraUseSource {
                cinematic_id: 444,
                event_id: 0,
            },
        )
    );
    let _ = send_rx.try_recv().expect("TriggerCinematic sent");
    assert_eq!(session.represented_cinematic_like_cpp(), Some(444));
    assert_eq!(session.represented_cinematic_camera_index_like_cpp(), -1);

    session
        .handle_next_cinematic_camera(WorldPacket::new_empty())
        .await;
    session
        .handle_next_cinematic_camera(WorldPacket::new_empty())
        .await;
    session
        .handle_next_cinematic_camera(WorldPacket::new_empty())
        .await;
    session
        .handle_next_cinematic_camera(WorldPacket::new_empty())
        .await;
    assert_eq!(
        session.represented_cinematic_next_camera_events_like_cpp(),
        &[11, 22, 33]
    );
    assert_eq!(session.represented_cinematic_camera_index_like_cpp(), 3);
    assert!(send_rx.try_recv().is_err());

    for _ in 0..8 {
        session
            .handle_next_cinematic_camera(WorldPacket::new_empty())
            .await;
    }
    assert_eq!(
        session.represented_cinematic_next_camera_events_like_cpp(),
        &[11, 22, 33]
    );
}

#[tokio::test]
async fn additional_status_unhandled_null_family_is_silent_like_cpp_handle_null() {
    let (mut session, send_rx) = make_session();

    session
        .handle_logout_instant(WorldPacket::new_empty())
        .await;
    session
        .handle_spawn_tracking_update(WorldPacket::new_empty())
        .await;
    session
        .handle_time_adjustment_response(WorldPacket::new_empty())
        .await;
    session
        .handle_update_area_trigger_visual(WorldPacket::new_empty())
        .await;
    session
        .handle_update_spell_visual(WorldPacket::new_empty())
        .await;
    session.handle_used_follow(WorldPacket::new_empty()).await;

    assert!(send_rx.try_recv().is_err());
}
