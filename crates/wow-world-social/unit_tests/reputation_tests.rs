// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Reputation handler tests migrated from `wow-world` under `#1441` T2.

use std::sync::Arc;

use crate::test_host_support::SocialTestHost;
use wow_constants::reputation::{ReputationFlagsLikeCpp, ReputationRankLikeCpp};
use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_data::progression_rewards::{FactionEntry, FactionStore};
use wow_packet::WorldPacket;
use wow_progression::mgr::FactionStateLikeCpp;

#[tokio::test]
async fn request_forced_reactions_sends_cpp_packet_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.fixtures
        .progression
        .reputation_mgr_like_cpp_mut()
        .apply_force_reaction_like_cpp(72, ReputationRankLikeCpp::Hostile, true);

    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::RequestForcedReactions as u16);
    host.reputation_cx()
        .handle_request_forced_reactions(pkt)
        .await;

    let bytes = send_rx.try_recv().expect("forced reactions packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::SetForcedReactions as u16
    );
    assert_eq!(&bytes[2..6], &1u32.to_le_bytes());
    assert_eq!(&bytes[6..10], &72i32.to_le_bytes());
    assert_eq!(
        &bytes[10..14],
        &(ReputationRankLikeCpp::Hostile.as_u8() as i32).to_le_bytes()
    );
}

#[tokio::test]
async fn set_faction_at_war_handlers_mark_reputation_state_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.fixtures.identity.player_race = 1;
    host.fixtures.identity.player_class = 1;
    host.fixtures.identity.player_level = 10;
    let mut faction = FactionEntry::for_test_like_cpp(72, 4);
    faction.reputation_flags[0] = ReputationFlagsLikeCpp::VISIBLE.bits();
    host.catalogs.factions.store = Some(Arc::new(FactionStore::from_entries([faction])));
    host.hub_mut().initialize_reputation_mgr_like_cpp();

    let mut at_war = WorldPacket::new_empty();
    at_war.write_uint16(ClientOpcodes::SetFactionAtWar as u16);
    at_war.write_uint16(4);
    host.reputation_cx().handle_set_faction_at_war(at_war).await;

    let reputation = host.fixtures.progression.reputation_mgr_like_cpp();
    let state = reputation.get_state(4).expect("reputation state");
    assert!(state.flags.contains(ReputationFlagsLikeCpp::AT_WAR));
    assert!(state.need_send);
    assert!(state.need_save);
    assert!(send_rx.try_recv().is_err());

    let mut not_at_war = WorldPacket::new_empty();
    not_at_war.write_uint16(ClientOpcodes::SetFactionNotAtWar as u16);
    not_at_war.write_uint16(4);
    host.reputation_cx()
        .handle_set_faction_not_at_war(not_at_war)
        .await;

    let reputation = host.fixtures.progression.reputation_mgr_like_cpp();
    let state = reputation.get_state(4).expect("reputation state");
    assert!(!state.flags.contains(ReputationFlagsLikeCpp::AT_WAR));
    assert!(state.need_send);
    assert!(state.need_save);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn set_faction_inactive_marks_visible_state_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.fixtures
        .progression
        .reputation_mgr_like_cpp_mut()
        .insert_state_for_test_like_cpp(FactionStateLikeCpp::new_like_cpp(
            72,
            4,
            ReputationFlagsLikeCpp::VISIBLE,
        ));

    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::SetFactionInactive as u16);
    pkt.write_uint32(4);
    pkt.write_bit(true);
    pkt.flush_bits();
    host.reputation_cx().handle_set_faction_inactive(pkt).await;

    let reputation = host.fixtures.progression.reputation_mgr_like_cpp();
    let state = reputation.get_state(4).expect("reputation state");
    assert!(state.flags.contains(ReputationFlagsLikeCpp::INACTIVE));
    assert!(state.need_send);
    assert!(state.need_save);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn set_watched_faction_records_active_player_index_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::SetWatchedFaction as u16);
    pkt.write_uint32(42);
    host.reputation_cx().handle_set_watched_faction(pkt).await;

    assert_eq!(host.hub_ref().watched_faction_index_like_cpp(), 42);
    assert!(send_rx.try_recv().is_err());
}
