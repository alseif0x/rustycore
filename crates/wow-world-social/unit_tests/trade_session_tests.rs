// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session trade handler tests migrated from `wow-world` under `#1441` T2.

use crate::test_host_support::SocialTestHost;
use crate::{
    player_trade_state_snapshot_like_cpp, resolved_represented_active_trade_partner_like_cpp,
};
use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{
    TRADE_STATUS_CANCELLED_LIKE_CPP, TRADE_STATUS_INITIATED_LIKE_CPP,
    TRADE_STATUS_PLAYER_BUSY_LIKE_CPP, TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP,
};

#[tokio::test]
async fn cancel_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_cancel_trade(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_trade_cancel_statuses_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn cancel_trade_cancels_represented_trade_and_sends_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_cancel_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_trade_cancel_statuses_like_cpp(),
        &[TRADE_STATUS_CANCELLED_LIKE_CPP]
    );
    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_CANCELLED_LIKE_CPP << 2);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn unaccept_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_unaccept_trade(WorldPacket::new_empty())
        .await;

    assert!(
        !player_trade_state_snapshot_like_cpp(&host.core, &host.social)
            .flatten()
            .is_some_and(|trade| trade.accepted)
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn busy_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_busy_trade(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_trade_cancel_statuses_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn busy_trade_cancels_represented_trade_and_sends_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_busy_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_trade_cancel_statuses_like_cpp(),
        &[TRADE_STATUS_PLAYER_BUSY_LIKE_CPP]
    );
    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_PLAYER_BUSY_LIKE_CPP << 1);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn begin_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_begin_trade(WorldPacket::new_empty())
        .await;

    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn begin_trade_sends_initiated_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_begin_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social).flatten(),
        Some(partner_guid)
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_INITIATED_LIKE_CPP << 2);
    assert_eq!(
        u32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]),
        0
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn ignore_trade_without_active_trade_is_noop_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.trade_cx()
        .handle_ignore_trade(WorldPacket::new_empty())
        .await;

    assert!(
        host.social
            .represented_trade_cancel_statuses_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn ignore_trade_cancels_represented_trade_and_sends_status_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let partner_guid = ObjectGuid::create_player(1, 88);
    host.trade_cx()
        .set_represented_active_trade_partner_like_cpp(Some(partner_guid));

    host.trade_cx()
        .handle_ignore_trade(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social.represented_trade_cancel_statuses_like_cpp(),
        &[TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP]
    );
    assert!(
        resolved_represented_active_trade_partner_like_cpp(&host.core, &host.social)
            .flatten()
            .is_none()
    );
    let bytes = send_rx.try_recv().expect("trade status");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::TradeStatus as u16
    );
    assert_eq!(bytes[2], TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP << 2);
    assert!(send_rx.try_recv().is_err());
}
