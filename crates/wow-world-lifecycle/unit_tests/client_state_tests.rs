// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Client-state handler regression tests migrated from `wow-world` under
//! `#1441` T3a onto [`LifecycleTestHost`].

use wow_constants::ServerOpcodes;
use wow_core::{ObjectGuid, Position};
use wow_packet::WorldPacket;

use crate::test_host_support::LifecycleTestHost;

#[tokio::test]
async fn set_action_bar_toggles_updates_active_player_field_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let player_guid = ObjectGuid::create_player(1, 9001);
    host.set_player_guid(Some(player_guid));
    host.hub_mut()
        .set_player_map_position_like_cpp(571, Position::new(1.0, 2.0, 3.0, 0.0));

    host.client_state_cx()
        .handle_set_action_bar_toggles(WorldPacket::from_bytes(&[0x2d]))
        .await;

    assert_eq!(
        host.hub_ref().active_player_multi_action_bars_like_cpp(),
        0x2d
    );
    let sent = send_rx.try_recv().expect("VALUES update packet");
    assert_eq!(
        u16::from_le_bytes([sent[0], sent[1]]),
        ServerOpcodes::UpdateObject as u16
    );
}

#[tokio::test]
async fn set_action_bar_toggles_short_packet_does_not_mutate_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    host.set_player_guid(Some(ObjectGuid::create_player(1, 9002)));
    host.client_state_cx()
        .handle_set_action_bar_toggles(WorldPacket::from_bytes(&[]))
        .await;

    assert_eq!(host.hub_ref().active_player_multi_action_bars_like_cpp(), 0);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn set_advanced_combat_logging_sets_and_clears_player_state_like_cpp() {
    let (mut host, _send_rx) = LifecycleTestHost::new();

    let mut enable = WorldPacket::new_empty();
    enable.write_bit(true);
    enable.flush_bits();
    enable.reset_read();
    host.client_state_cx()
        .handle_set_advanced_combat_logging(enable)
        .await;
    assert!(
        host.hub_ref()
            .represented_advanced_combat_logging_enabled_like_cpp()
    );

    let mut disable = WorldPacket::new_empty();
    disable.write_bit(false);
    disable.flush_bits();
    disable.reset_read();
    host.client_state_cx()
        .handle_set_advanced_combat_logging(disable)
        .await;
    assert!(
        !host
            .hub_ref()
            .represented_advanced_combat_logging_enabled_like_cpp()
    );
}

#[tokio::test]
async fn set_advanced_combat_logging_short_packet_does_not_change_state_like_cpp() {
    let (mut host, _send_rx) = LifecycleTestHost::new();
    host.hub_mut()
        .represented_set_advanced_combat_logging_like_cpp(true);

    host.client_state_cx()
        .handle_set_advanced_combat_logging(WorldPacket::from_bytes(&[]))
        .await;

    assert!(
        host.hub_ref()
            .represented_advanced_combat_logging_enabled_like_cpp()
    );
}

#[tokio::test]
async fn set_ammo_is_silent_like_cpp_debug_only_handler() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_set_ammo(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn set_game_event_debug_view_state_is_silent_like_cpp_debug_only_handler() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_set_game_event_debug_view_state(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn add_battlenet_friend_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_add_battlenet_friend(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn set_insert_items_left_to_right_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_set_insert_items_left_to_right(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn client_telemetry_null_family_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    for _ in 0..5 {
        host.client_state_cx()
            .handle_client_telemetry_null_like_cpp(WorldPacket::new_empty())
            .await;
    }

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn unhandled_client_null_family_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    for _ in 0..5 {
        host.client_state_cx()
            .handle_unhandled_client_null_like_cpp(WorldPacket::new_empty())
            .await;
    }

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn showing_helm_and_cloak_are_silent_like_cpp_debug_only_handlers() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_showing_helm(WorldPacket::new_empty())
        .await;
    host.client_state_cx()
        .handle_showing_cloak(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn loading_screen_notify_is_silent_like_cpp_todo_handler() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(571);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.reset_read();

    host.client_state_cx()
        .handle_loading_screen_notify(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn violence_level_is_silent_like_cpp_todo_handler() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint8(2);
    pkt.reset_read();

    host.client_state_cx().handle_violence_level(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn override_screen_flash_is_handle_null_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_override_screen_flash(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn queued_messages_end_is_handle_null_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_queued_messages_end(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn get_account_character_list_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_get_account_character_list(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn get_account_notifications_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_get_account_notifications(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn report_client_variables_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_report_client_variables(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn report_frozen_while_loading_map_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_report_frozen_while_loading_map(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn log_streaming_error_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_log_streaming_error(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn complete_movie_clears_active_movie_and_records_script_hook_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_complete_movie(WorldPacket::new_empty())
        .await;
    assert_eq!(host.hub_ref().represented_movie_like_cpp(), None);
    assert!(
        host.fixtures
            .presentation
            .represented_movie_complete_events_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    let _ = host
        .hub_mut()
        .with_player_cinematic_state_like_cpp(|state| state.set_movie_like_cpp(Some(177)));
    host.client_state_cx()
        .handle_complete_movie(WorldPacket::new_empty())
        .await;

    assert_eq!(host.hub_ref().represented_movie_like_cpp(), None);
    assert_eq!(
        host.fixtures
            .presentation
            .represented_movie_complete_events_like_cpp(),
        &[177]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn complete_cinematic_clears_active_cinematic_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_complete_cinematic(WorldPacket::new_empty())
        .await;
    assert_eq!(host.hub_ref().represented_cinematic_like_cpp(), None);
    assert!(
        host.fixtures
            .presentation
            .represented_cinematic_end_events_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    let _ = host
        .hub_mut()
        .with_player_cinematic_state_like_cpp(|state| state.begin_cinematic_like_cpp(444, [0; 8]));
    host.client_state_cx()
        .handle_complete_cinematic(WorldPacket::new_empty())
        .await;

    assert_eq!(host.hub_ref().represented_cinematic_like_cpp(), None);
    assert_eq!(
        host.fixtures
            .presentation
            .represented_cinematic_end_events_like_cpp(),
        &[444]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn unhandled_movement_null_family_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    for _ in 0..19 {
        host.client_state_cx()
            .handle_unhandled_client_null_like_cpp(WorldPacket::new_empty())
            .await;
    }

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn report_keybinding_execution_counts_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_report_keybinding_execution_counts(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn query_countdown_timer_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.client_state_cx()
        .handle_request_countdown_timer(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}
