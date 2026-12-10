// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session arena-team handler unit tests migrated out of `wow-world`
//! (`#1441` T2b).

use wow_packet::WorldPacket;

use crate::test_host_support::SocialTestHost;

#[tokio::test]
async fn arena_team_decline_clears_invited_arena_team_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut hub = wow_world_core::session::HubMut {
        core: &mut host.core,
        catalogs: &mut host.catalogs,
        config: &mut host.config,
        fixtures: &mut host.fixtures,
    };
    host.social
        .set_represented_arena_team_id_invited_like_cpp(&mut hub, 12_345);

    host.arena_team_cx()
        .handle_arena_team_decline(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social
            .represented_arena_team_id_invited_like_cpp(host.hub_ref()),
        0
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_accept_without_manager_preserves_invited_id_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut hub = wow_world_core::session::HubMut {
        core: &mut host.core,
        catalogs: &mut host.catalogs,
        config: &mut host.config,
        fixtures: &mut host.fixtures,
    };
    host.social
        .set_represented_arena_team_id_invited_like_cpp(&mut hub, 12_345);

    host.arena_team_cx()
        .handle_arena_team_accept(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.social
            .represented_arena_team_id_invited_like_cpp(host.hub_ref()),
        12_345
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_leave_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.arena_team_cx()
        .handle_arena_team_leave(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_remove_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);
    pkt.write_bits(6, 9);
    pkt.write_string("Target");

    host.arena_team_cx().handle_arena_team_remove(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_disband_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);

    host.arena_team_cx().handle_arena_team_disband(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_leader_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);
    pkt.write_bits(6, 9);
    pkt.write_string("Leader");

    host.arena_team_cx().handle_arena_team_leader(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn query_arena_team_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);

    host.arena_team_cx().handle_query_arena_team(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_roster_unknown_team_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut request = WorldPacket::new_empty();
    request.write_uint32(1234);

    host.arena_team_cx().handle_arena_team_roster(request).await;

    assert!(send_rx.try_recv().is_err());
}
