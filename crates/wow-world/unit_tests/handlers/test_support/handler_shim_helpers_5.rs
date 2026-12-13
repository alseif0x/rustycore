// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_packet::packets::movement::MovementInfo;
use wow_packet::packets::vehicle::{
    MoveChangeVehicleSeats, MoveDismissVehicle, RequestVehicleNextSeat, RequestVehiclePrevSeat,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_application::SpellHandlerHostLikeCpp;
use wow_world_entities::VehicleHandlerCxLikeCpp;
use wow_world_instances::GroupHandlerCxLikeCpp;
use wow_world_social::{SocialGroupHandlerCxLikeCpp, TradeHandlerCxLikeCpp, TradePolicyLikeCpp};

use crate::session::{GroupInvitePolicyLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};

// ── Vehicle ───────────────────────────────────────────────────────

fn vehicle_test_cx(session: &mut WorldSession) -> VehicleHandlerCxLikeCpp<'_> {
    VehicleHandlerCxLikeCpp::new(crate::session::hub_mut(session))
}

pub(crate) async fn req_vehicle_prev_seat(session: &mut WorldSession) {
    vehicle_test_cx(session)
        .handle_request_vehicle_prev_seat(RequestVehiclePrevSeat)
        .await;
}

pub(crate) async fn req_vehicle_next_seat(session: &mut WorldSession) {
    vehicle_test_cx(session)
        .handle_request_vehicle_next_seat(RequestVehicleNextSeat)
        .await;
}

pub(crate) fn req_adjacent_vehicle_seat(session: &mut WorldSession, next: bool) -> bool {
    vehicle_test_cx(session).represented_request_adjacent_vehicle_seat_like_cpp(next)
}

pub(crate) fn req_vehicle_exit(session: &mut WorldSession) -> bool {
    let changed = vehicle_test_cx(session).represented_request_vehicle_exit_like_cpp();
    if changed {
        session.sync_player_registry_state_like_cpp();
    }
    changed
}

pub(crate) async fn move_dismiss_vehicle(session: &mut WorldSession, packet: MoveDismissVehicle) {
    wow_world_entities::handle_move_dismiss_vehicle(session, packet).await
}

pub(crate) async fn move_change_vehicle_seats(
    session: &mut WorldSession,
    packet: MoveChangeVehicleSeats,
) {
    wow_world_entities::handle_move_change_vehicle_seats(session, packet).await
}

pub(crate) fn rep_move_dismiss_vehicle(
    session: &mut WorldSession,
    status: &mut MovementInfo,
) -> bool {
    wow_world_entities::represented_move_dismiss_vehicle_like_cpp(session, status)
}

pub(crate) fn rep_move_change_vehicle_seats(
    session: &mut WorldSession,
    status: &mut MovementInfo,
    dst_vehicle: ObjectGuid,
    dst_seat_index: u8,
) -> bool {
    wow_world_entities::represented_move_change_vehicle_seats_like_cpp(
        session,
        status,
        dst_vehicle,
        dst_seat_index,
    )
}

pub(crate) fn req_vehicle_switch_seat(
    session: &mut WorldSession,
    requested_vehicle: ObjectGuid,
    seat_index: u8,
) -> bool {
    wow_world_entities::represented_request_vehicle_switch_seat_like_cpp(
        session,
        requested_vehicle,
        seat_index,
    )
}

pub(crate) fn ride_vehicle_interact(session: &mut WorldSession, vehicle: ObjectGuid) -> bool {
    wow_world_entities::represented_ride_vehicle_interact_like_cpp(session, vehicle)
}

// ── Spell ─────────────────────────────────────────────────────────

async fn dispatch_registered_spell(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered spell handler");
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, pkt).await;
}

pub(crate) async fn cancel_cast(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelCast, pkt).await;
}

pub(crate) async fn cancel_aura(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelAura, pkt).await;
}

pub(crate) async fn cancel_auto_repeat_spell(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelAutoRepeatSpell, pkt).await;
}

pub(crate) async fn cancel_channelling(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelChannelling, pkt).await;
}

pub(crate) async fn cancel_growth_aura(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelGrowthAura, pkt).await;
}

pub(crate) async fn cancel_mount_aura(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelMountAura, pkt).await;
}

pub(crate) async fn cancel_queued_spell(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::CancelQueuedSpell, pkt).await;
}

pub(crate) async fn pet_cancel_aura(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::PetCancelAura, pkt).await;
}

pub(crate) async fn totem_destroyed(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_spell(session, ClientOpcodes::TotemDestroyed, pkt).await;
}

pub(crate) fn cancel_client_cast_req(session: &mut WorldSession, spell_id: Option<i32>) {
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    session
        .spell_handler_cx_like_cpp(&catalogs)
        .cancel_client_cast_request_like_cpp(spell_id);
}

pub(crate) fn remove_cancelable_owned_aura(
    session: &mut WorldSession,
    spell_id: i32,
    caster_guid: ObjectGuid,
) -> usize {
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    session
        .spell_handler_cx_like_cpp(&catalogs)
        .remove_represented_cancelable_owned_aura_like_cpp(spell_id, caster_guid)
}

pub(crate) fn remove_cancelable_mount_auras(session: &mut WorldSession) -> usize {
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    session
        .spell_handler_cx_like_cpp(&catalogs)
        .remove_represented_mount_auras_cancelable_like_cpp()
}

// ── Trade & Duel ──────────────────────────────────────────────────

fn trade_test_cx(session: &mut WorldSession) -> TradeHandlerCxLikeCpp<'_> {
    let active_loot_guid = session.loot.active_loot_guid_like_cpp();
    let (social, inventory, spell_state, hub) = crate::session::split_trade_mut(session);
    TradeHandlerCxLikeCpp::new(hub, social, inventory, spell_state)
        .with_active_loot_guid_like_cpp(active_loot_guid)
}

pub(crate) async fn initiate_trade_with_policy(
    session: &mut WorldSession,
    pkt: WorldPacket,
    policy: TradePolicyLikeCpp,
) {
    let logging_out = session.lifecycle.is_logging_out_like_cpp();
    trade_test_cx(session)
        .with_initiate_context_like_cpp(policy, logging_out)
        .handle_initiate_trade(pkt)
        .await;
}

pub(crate) async fn cancel_trade(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_cancel_trade(pkt).await;
}

pub(crate) async fn accept_trade(session: &mut WorldSession, mut pkt: WorldPacket) {
    let Ok(packet) = wow_packet::packets::misc::AcceptTrade::read(&mut pkt) else {
        return;
    };
    let generator = session.id_generators_for_test_like_cpp().item;
    wow_world_social::accept_trade_like_cpp(session, packet.state_index, generator).await;
}

pub(crate) async fn continue_pending_trade_commit(session: &mut WorldSession) {
    let generator = session.id_generators_for_test_like_cpp().item;
    wow_world_social::continue_pending_trade_commit_like_cpp(session, generator).await;
}

pub(crate) async fn clear_trade_item(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_clear_trade_item(pkt).await;
}

pub(crate) async fn set_trade_item(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_set_trade_item(pkt).await;
}

pub(crate) async fn set_trade_gold(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_set_trade_gold(pkt).await;
}

pub(crate) async fn unaccept_trade(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_unaccept_trade(pkt).await;
}

pub(crate) async fn busy_trade(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_busy_trade(pkt).await;
}

pub(crate) async fn begin_trade(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_begin_trade(pkt).await;
}

pub(crate) async fn set_trade_spell(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_set_trade_spell(pkt);
}

pub(crate) async fn can_duel(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_can_duel(pkt);
}

pub(crate) async fn duel_response(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_duel_response(pkt);
}

pub(crate) async fn ignore_trade(session: &mut WorldSession, pkt: WorldPacket) {
    trade_test_cx(session).handle_ignore_trade(pkt).await;
}

// ── Group ─────────────────────────────────────────────────────────

fn group_test_cx<'a>(
    session: &'a mut WorldSession,
    policy: &'a GroupInvitePolicyLikeCpp,
) -> GroupHandlerCxLikeCpp<'a> {
    let (social, lifecycle, loot, instances, hub) =
        crate::session::split_group_handler_states_mut(session);
    GroupHandlerCxLikeCpp::new(social, lifecycle, loot, instances, policy, hub, cfg!(test))
}

pub(crate) async fn set_loot_method(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_set_loot_method(pkt)
        .await;
}

pub(crate) async fn silence_party_talker(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_silence_party_talker(pkt)
        .await;
}

pub(crate) async fn set_role(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_set_role(pkt)
        .await;
}

pub(crate) async fn initiate_role_poll(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_initiate_role_poll(pkt)
        .await;
}

pub(crate) async fn update_raid_target(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_update_raid_target(pkt)
        .await;
}

pub(crate) async fn req_party_join_updates(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_request_party_join_updates(pkt)
        .await;
}

pub(crate) async fn req_party_member_stats(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_request_party_member_stats(pkt)
        .await;
}

pub(crate) async fn do_ready_check(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_do_ready_check(pkt)
        .await;
}

pub(crate) async fn low_level_raid1(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_low_level_raid1(pkt)
        .await;
}

pub(crate) async fn low_level_raid2(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_low_level_raid2(pkt)
        .await;
}

pub(crate) async fn minimap_ping(session: &mut WorldSession, pkt: WorldPacket) {
    let (social, hub) = crate::session::split_social_mut(session);
    SocialGroupHandlerCxLikeCpp::new(social, hub)
        .handle_minimap_ping(pkt)
        .await;
}

pub(crate) async fn set_party_leader(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_set_party_leader(pkt)
        .await;
}

pub(crate) async fn set_assistant_leader(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_set_assistant_leader(pkt)
        .await;
}

pub(crate) async fn set_everyone_is_assistant(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_set_everyone_is_assistant(pkt)
        .await;
}

pub(crate) async fn set_party_assignment(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_set_party_assignment(pkt)
        .await;
}

pub(crate) async fn change_sub_group(session: &mut WorldSession, pkt: WorldPacket) {
    let tail = {
        let policy = session.group_invite_policy_for_test_like_cpp();
        group_test_cx(session, &policy)
            .handle_change_sub_group(pkt)
            .await
    };
    wow_world_instances::apply_group_publication_tail_like_cpp(session, tail).await;
}

pub(crate) async fn swap_sub_groups(session: &mut WorldSession, pkt: WorldPacket) {
    let tail = {
        let policy = session.group_invite_policy_for_test_like_cpp();
        group_test_cx(session, &policy)
            .handle_swap_sub_groups(pkt)
            .await
    };
    wow_world_instances::apply_group_publication_tail_like_cpp(session, tail).await;
}

pub(crate) async fn leave_group(session: &mut WorldSession, pkt: WorldPacket) {
    let tail = {
        let policy = session.group_invite_policy_for_test_like_cpp();
        group_test_cx(session, &policy)
            .handle_leave_group(pkt)
            .await
    };
    wow_world_instances::apply_group_publication_tail_like_cpp(session, tail).await;
}

pub(crate) async fn convert_raid(session: &mut WorldSession, pkt: WorldPacket) {
    let tail = {
        let policy = session.group_invite_policy_for_test_like_cpp();
        group_test_cx(session, &policy)
            .handle_convert_raid(pkt)
            .await
    };
    wow_world_instances::apply_group_publication_tail_like_cpp(session, tail).await;
}

pub(crate) async fn party_invite_response(session: &mut WorldSession, pkt: WorldPacket) {
    let tail = {
        let policy = session.group_invite_policy_for_test_like_cpp();
        group_test_cx(session, &policy)
            .handle_party_invite_response(pkt)
            .await
    };
    wow_world_instances::apply_group_publication_tail_like_cpp(session, tail).await;
}

pub(crate) async fn party_invite_with_policy(
    session: &mut WorldSession,
    pkt: WorldPacket,
    policy: &GroupInvitePolicyLikeCpp,
) {
    group_test_cx(session, policy)
        .handle_party_invite(pkt)
        .await;
}

pub(crate) async fn party_invite(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_party_invite(pkt)
        .await;
}

pub(crate) async fn random_roll(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_random_roll(pkt)
        .await;
}

pub(crate) async fn opt_out_of_loot(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = session.group_invite_policy_for_test_like_cpp();
    group_test_cx(session, &policy)
        .handle_opt_out_of_loot(pkt)
        .await;
}

pub(crate) async fn party_uninvite(session: &mut WorldSession, pkt: WorldPacket) {
    let tail = {
        let policy = session.group_invite_policy_for_test_like_cpp();
        group_test_cx(session, &policy)
            .handle_party_uninvite(pkt)
            .await
    };
    wow_world_instances::apply_group_publication_tail_like_cpp(session, tail).await;
}
