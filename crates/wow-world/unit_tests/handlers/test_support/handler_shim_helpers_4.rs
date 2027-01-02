// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use crate::handlers::test_support::session_shim_helpers_14 as s14;
use wow_constants::ClientOpcodes;
use wow_packet::WorldPacket;
use wow_packet::packets::character::CharCustomize;
use wow_packet::packets::misc::{
    AuctionListItems, AuctionPlaceBid, AuctionRemoveItem, AuctionReplicateItems, AuctionSellItem,
};
use wow_world_lifecycle::ClientStateHandlerCxLikeCpp;

use crate::session::WorldSession;

fn client_state_test_cx(session: &mut WorldSession) -> ClientStateHandlerCxLikeCpp<'_> {
    ClientStateHandlerCxLikeCpp::new(crate::session::hub_mut(session))
}

pub(crate) async fn logout_instant(session: &mut WorldSession, pkt: WorldPacket) {
    client_state_test_cx(session)
        .handle_logout_instant(pkt)
        .await;
}

pub(crate) async fn next_cinematic_camera(session: &mut WorldSession, pkt: WorldPacket) {
    client_state_test_cx(session)
        .handle_next_cinematic_camera(pkt)
        .await;
}

pub(crate) async fn spawn_tracking_update(session: &mut WorldSession, pkt: WorldPacket) {
    client_state_test_cx(session)
        .handle_spawn_tracking_update(pkt)
        .await;
}

pub(crate) async fn time_adjustment_response(session: &mut WorldSession, pkt: WorldPacket) {
    client_state_test_cx(session)
        .handle_time_adjustment_response(pkt)
        .await;
}

pub(crate) async fn update_spell_visual(session: &mut WorldSession, pkt: WorldPacket) {
    client_state_test_cx(session)
        .handle_update_spell_visual(pkt)
        .await;
}

pub(crate) async fn used_follow(session: &mut WorldSession, pkt: WorldPacket) {
    client_state_test_cx(session).handle_used_follow(pkt).await;
}

async fn dispatch_registered_character(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered character handler");
    let catalogs = s14::handler_catalogs(&session);
    (entry.handler)(session, &catalogs, pkt).await;
}

pub(crate) async fn alter_appearance(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_character(session, ClientOpcodes::AlterAppearance, pkt).await;
}

pub(crate) async fn confirm_barbers_choice(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_character(session, ClientOpcodes::ConfirmBarbersChoice, pkt).await;
}

pub(crate) async fn set_player_declined_names(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_character(session, ClientOpcodes::SetPlayerDeclinedNames, pkt).await;
}

pub(crate) async fn opening_cinematic(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_character(session, ClientOpcodes::OpeningCinematic, pkt).await;
}

pub(crate) async fn enum_characters(session: &mut WorldSession) {
    dispatch_registered_character(
        session,
        ClientOpcodes::EnumCharacters,
        WorldPacket::new_empty(),
    )
    .await;
}

pub(crate) async fn char_customize(session: &mut WorldSession, request: CharCustomize) {
    let mut wire = WorldPacket::new_empty();
    wire.write_packed_guid(&request.guid);
    wire.write_uint8(request.sex_id);
    wire.write_uint32(request.customizations.len() as u32);
    for choice in &request.customizations {
        wire.write_int32(choice.option_id);
        wire.write_int32(choice.choice_id);
    }
    wire.write_bits(request.name.len() as u32, 6);
    wire.flush_bits();
    wire.write_string(&request.name);
    dispatch_registered_character(session, ClientOpcodes::CharCustomize, wire).await;
}

pub(crate) async fn auction_list_items(session: &mut WorldSession, packet: AuctionListItems) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auction_list_items(packet)
        .await;
}

pub(crate) async fn auction_place_bid(session: &mut WorldSession, packet: AuctionPlaceBid) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auction_place_bid(packet)
        .await;
}

pub(crate) async fn auction_remove_item(session: &mut WorldSession, packet: AuctionRemoveItem) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auction_remove_item(packet)
        .await;
}

pub(crate) async fn auction_sell_item(session: &mut WorldSession, packet: AuctionSellItem) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auction_sell_item(packet)
        .await;
}

pub(crate) async fn auction_replicate_items(
    session: &mut WorldSession,
    packet: AuctionReplicateItems,
) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auction_replicate_items(packet)
        .await;
}

pub(crate) async fn auctionable_token_sell(session: &mut WorldSession, pkt: WorldPacket) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auctionable_token_sell(pkt)
        .await;
}

pub(crate) async fn auctionable_token_sell_market(session: &mut WorldSession, pkt: WorldPacket) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_auctionable_token_sell_at_market_price(pkt)
        .await;
}

pub(crate) async fn commerce_token_get_log(session: &mut WorldSession, pkt: WorldPacket) {
    session
        .build_auction_handler_cx_like_cpp()
        .handle_commerce_token_get_log(pkt)
        .await;
}

async fn dispatch_registered_battle_pet(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered battle-pet handler");
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, pkt).await;
}

pub(crate) async fn bp_request_journal(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetRequestJournal, pkt).await;
}

pub(crate) async fn bp_request_journal_lock(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetRequestJournalLock, pkt).await;
}

pub(crate) async fn bp_clear_fanfare(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetClearFanfare, pkt).await;
}

pub(crate) async fn bp_set_flags(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetSetFlags, pkt).await;
}

pub(crate) async fn bp_set_battle_slot(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetSetBattleSlot, pkt).await;
}

pub(crate) async fn bp_summon(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetSummon, pkt).await;
}

pub(crate) async fn bp_update_notify(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::BattlePetUpdateNotify, pkt).await;
}

pub(crate) async fn query_bp_name(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::QueryBattlePetName, pkt).await;
}

pub(crate) async fn dismiss_critter(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_battle_pet(session, ClientOpcodes::DismissCritter, pkt).await;
}
