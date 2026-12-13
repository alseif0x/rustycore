// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Packet-dispatch thunks for [`super::register_client_state_handlers_like_cpp`].

use super::ClientStateHandlerHostLikeCpp;
use tracing::{trace, warn};
use wow_constants::ClientOpcodes;
use wow_handler::HandlerFuture;
use wow_packet::packets::auth::Ping;
use wow_packet::packets::misc::TimeSyncResponse;
use wow_packet::{ClientPacket, WorldPacket};

pub(super) fn handle_add_battlenet_friend_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_add_battlenet_friend(pkt)
            .await;
    })
}

pub(super) fn handle_client_telemetry_null_like_cpp_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_client_telemetry_null_like_cpp(pkt)
            .await;
    })
}

pub(super) fn handle_complete_cinematic_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_complete_cinematic(pkt)
            .await;
    })
}

pub(super) fn handle_complete_movie_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_complete_movie(pkt)
            .await;
    })
}

pub(super) fn handle_get_account_character_list_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_get_account_character_list(pkt)
            .await;
    })
}

pub(super) fn handle_get_account_notifications_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_get_account_notifications(pkt)
            .await;
    })
}

pub(super) fn handle_loading_screen_notify_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_loading_screen_notify(pkt)
            .await;
    })
}

pub(super) fn handle_log_streaming_error_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_log_streaming_error(pkt)
            .await;
    })
}

pub(super) fn handle_logout_instant_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_logout_instant(pkt)
            .await;
    })
}

pub(super) fn handle_next_cinematic_camera_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_next_cinematic_camera(pkt)
            .await;
    })
}

pub(super) fn handle_override_screen_flash_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_override_screen_flash(pkt)
            .await;
    })
}

pub(super) fn handle_queued_messages_end_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_queued_messages_end(pkt)
            .await;
    })
}

pub(super) fn handle_report_client_variables_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_report_client_variables(pkt)
            .await;
    })
}

pub(super) fn handle_report_enabled_addons_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_report_enabled_addons(pkt)
            .await;
    })
}

pub(super) fn handle_report_frozen_while_loading_map_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_report_frozen_while_loading_map(pkt)
            .await;
    })
}

pub(super) fn handle_report_keybinding_execution_counts_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_report_keybinding_execution_counts(pkt)
            .await;
    })
}

pub(super) fn handle_request_countdown_timer_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_request_countdown_timer(pkt)
            .await;
    })
}

pub(super) fn handle_set_action_bar_toggles_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_set_action_bar_toggles(pkt)
            .await;
    })
}

pub(super) fn handle_set_advanced_combat_logging_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_set_advanced_combat_logging(pkt)
            .await;
    })
}

pub(super) fn handle_set_ammo_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_set_ammo(pkt)
            .await;
    })
}

pub(super) fn handle_set_game_event_debug_view_state_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_set_game_event_debug_view_state(pkt)
            .await;
    })
}

pub(super) fn handle_set_insert_items_left_to_right_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_set_insert_items_left_to_right(pkt)
            .await;
    })
}

pub(super) fn handle_showing_cloak_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_showing_cloak(pkt)
            .await;
    })
}

pub(super) fn handle_showing_helm_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_showing_helm(pkt)
            .await;
    })
}

pub(super) fn handle_spawn_tracking_update_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_spawn_tracking_update(pkt)
            .await;
    })
}

pub(super) fn handle_time_adjustment_response_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_time_adjustment_response(pkt)
            .await;
    })
}

pub(super) fn handle_unhandled_client_null_like_cpp_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_unhandled_client_null_like_cpp(pkt)
            .await;
    })
}

pub(super) fn handle_update_spell_visual_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_update_spell_visual(pkt)
            .await;
    })
}

pub(super) fn handle_used_follow_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_used_follow(pkt)
            .await;
    })
}

pub(super) fn handle_violence_level_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_violence_level(pkt)
            .await;
    })
}

pub(super) fn battle_pay_get_product_list_stub_thunk<'a, S, C>(
    _session: &'a mut S,
    _catalogs: &'a C,
    _pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        trace!(
            "Stub handler for {:?} (0x{:04X}) — no response needed",
            ClientOpcodes::BattlePayGetProductList,
            ClientOpcodes::BattlePayGetProductList as u32
        );
    })
}

pub(super) fn battle_pay_get_purchase_list_stub_thunk<'a, S, C>(
    _session: &'a mut S,
    _catalogs: &'a C,
    _pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        trace!(
            "Stub handler for {:?} (0x{:04X}) — no response needed",
            ClientOpcodes::BattlePayGetPurchaseList,
            ClientOpcodes::BattlePayGetPurchaseList as u32
        );
    })
}

pub(super) fn update_vas_purchase_states_stub_thunk<'a, S, C>(
    _session: &'a mut S,
    _catalogs: &'a C,
    _pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        trace!(
            "Stub handler for {:?} (0x{:04X}) — no response needed",
            ClientOpcodes::UpdateVasPurchaseStates,
            ClientOpcodes::UpdateVasPurchaseStates as u32
        );
    })
}

pub(super) fn handle_server_time_offset_request_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    _pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .client_state_handler_cx_like_cpp(catalogs)
            .handle_server_time_offset_request()
            .await;
    })
}

pub(super) fn handle_time_sync_response_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match TimeSyncResponse::read(&mut pkt) {
            Ok(resp) => {
                session
                    .client_state_handler_cx_like_cpp(catalogs)
                    .handle_time_sync_response(resp)
                    .await;
            }
            Err(e) => warn!("Failed to read TimeSyncResponse: {e}"),
        }
    })
}

pub(super) fn handle_ping_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match Ping::read(&mut pkt) {
            Ok(ping) => {
                session
                    .client_state_handler_cx_like_cpp(catalogs)
                    .handle_ping(ping)
                    .await;
            }
            Err(e) => warn!("Failed to read Ping: {e}"),
        }
    })
}

/// The `#1263 F5 remaining families` `CMSG_SET_CURRENCY_FLAGS` entry: the legacy
/// closure forwarded the raw packet to the World shell, which still reads it.
pub(super) fn handle_set_currency_flags_thunk<'a, S, C>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: ClientStateHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move { session.handle_set_currency_flags(pkt).await })
}
