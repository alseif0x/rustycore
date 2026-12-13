// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scoped free helpers retired from 11 inline `src/session/**` files (Wave C).

use std::collections::HashMap;
use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_data::TavernAreaTriggerStoreLikeCpp;
use wow_entities::{PlayerResurrectionRequestLikeCpp, PlayerTradeStateLikeCpp};
use wow_packet::WorldPacket;
use wow_world_core::session::RepresentedActivateTaxiLikeCpp;
use wow_world_quest::{
    VisibilityRefreshCxLikeCpp, update_visible_gameobjects_like_cpp as quest_update_visible_gos,
    update_visible_spell_clicks_like_cpp as quest_update_visible_spell_clicks,
};
use wow_world_social::TradeHandlerCxLikeCpp;

use crate::session::{
    MovementUnderMapDamageEvent, RepresentedAdventureMapStartQuestLikeCpp,
    RepresentedAuctionReplicateRequestLikeCpp, RepresentedConfirmBarbersChoiceLikeCpp,
    RepresentedConfirmRespecWipeLikeCpp, RepresentedDuelRequestedLikeCpp,
    RepresentedQuestObjectiveProgressEventLikeCpp, RepresentedVehicleEnterRequestLikeCpp,
    RepresentedVehicleSeatChangeRequestLikeCpp, RepresentedVehicleSeatSpellClickRequestLikeCpp,
    WorldSession,
};

// quest/state
pub(crate) fn represented_auction_replicate_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedAuctionReplicateRequestLikeCpp] {
    session
        .inventory
        .represented_auction_replicate_requests_like_cpp()
}

pub(crate) fn represented_resurrection_request_like_cpp(
    session: &WorldSession,
) -> Option<PlayerResurrectionRequestLikeCpp> {
    wow_world_spell::player_resurrection_state_snapshot_like_cpp(session)
        .and_then(|state| state.request)
}

pub(crate) fn represented_duel_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedDuelRequestedLikeCpp] {
    session.social.represented_duel_requests_for_test_like_cpp()
}

pub(crate) fn represented_vehicle_seat_change_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedVehicleSeatChangeRequestLikeCpp] {
    &session
        .fixtures
        .vehicles
        .represented_vehicle_seat_change_requests_like_cpp
}

pub(crate) fn represented_vehicle_seat_spell_click_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedVehicleSeatSpellClickRequestLikeCpp] {
    &session
        .fixtures
        .vehicles
        .represented_vehicle_seat_spell_click_requests_like_cpp
}

pub(crate) fn represented_vehicle_enter_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedVehicleEnterRequestLikeCpp] {
    &session
        .fixtures
        .vehicles
        .represented_vehicle_enter_requests_like_cpp
}

pub(crate) fn represented_activate_taxi_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedActivateTaxiLikeCpp] {
    &session
        .fixtures
        .vehicles
        .represented_activate_taxi_requests_like_cpp
}

pub(crate) fn represented_confirm_respec_wipe_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedConfirmRespecWipeLikeCpp] {
    &session
        .fixtures
        .progression
        .represented_confirm_respec_wipe_requests_like_cpp
}

pub(crate) fn represented_adventure_map_start_quest_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedAdventureMapStartQuestLikeCpp] {
    session
        .instances
        .represented_adventure_map_start_quest_requests_for_test_like_cpp()
}

// social/trade
pub(crate) fn player_trade_state_snapshot_like_cpp(
    session: &WorldSession,
) -> Option<Option<PlayerTradeStateLikeCpp>> {
    wow_world_social::player_trade_state_snapshot_like_cpp(&session.core, &session.social)
}

pub(crate) fn mutate_player_trade_state_like_cpp<R>(
    session: &mut WorldSession,
    mutate: impl FnOnce(&mut Option<PlayerTradeStateLikeCpp>) -> R,
) -> Option<R> {
    let (social, inventory, spell_state, hub) = crate::session::split_trade_mut(session);
    TradeHandlerCxLikeCpp::new(hub, social, inventory, spell_state)
        .mutate_player_trade_state_like_cpp(mutate)
}

pub(crate) fn represented_active_trade_partner_like_cpp(
    session: &WorldSession,
) -> Option<ObjectGuid> {
    wow_world_social::resolved_represented_active_trade_partner_like_cpp(
        &session.core,
        &session.social,
    )
    .expect("test Player trade owner must resolve")
}

pub(crate) fn represented_trade_accepted_like_cpp(session: &WorldSession) -> bool {
    player_trade_state_snapshot_like_cpp(session)
        .flatten()
        .is_some_and(|state| state.accepted)
}

pub(crate) fn set_represented_trade_accepted_like_cpp_for_test(
    session: &mut WorldSession,
    accepted: bool,
) {
    let _ = session.set_represented_trade_accepted_like_cpp_for_command(accepted);
}

// money/operations
pub(crate) async fn money_changed_like_cpp(session: &mut WorldSession, new_money: u64) {
    let Some(old_money) = crate::handlers::test_support::sf::resolved_money(session) else {
        return;
    };
    session
        .quest_state
        .enqueue_represented_quest_objective_progress_like_cpp(
            RepresentedQuestObjectiveProgressEventLikeCpp::MoneyChanged {
                old_money,
                new_money,
            },
        );
    crate::handlers::test_support::session_shim_helpers_11::drain_represented_quest_objective_progress_like_cpp(session)
        .await;
}

pub(crate) async fn apply_player_money_change_like_cpp(
    session: &mut WorldSession,
    old_money: u64,
    new_money: u64,
) {
    if !wow_world_inventory::stage_player_money_change_like_cpp(session, old_money, new_money) {
        return;
    }
    crate::handlers::test_support::session_shim_helpers_11::drain_represented_quest_objective_progress_like_cpp(session)
        .await;
}

pub(crate) async fn currency_changed_like_cpp(
    session: &mut WorldSession,
    currency_id: u32,
    change: i32,
) {
    session
        .quest_state
        .enqueue_represented_quest_objective_progress_like_cpp(
            RepresentedQuestObjectiveProgressEventLikeCpp::CurrencyChanged {
                currency_id,
                change,
            },
        );
    crate::handlers::test_support::session_shim_helpers_11::drain_represented_quest_objective_progress_like_cpp(session)
        .await;
}

// world_state/operations
pub(crate) fn handle_represented_tavern_area_trigger_like_cpp(
    session: &mut WorldSession,
    trigger_id: u32,
    entered: bool,
) -> bool {
    let taverns = session
        .catalogs
        .tavern_area_trigger_store
        .clone()
        .unwrap_or_else(|| Arc::new(TavernAreaTriggerStoreLikeCpp::default()));
    wow_world_instances::handle_represented_tavern_area_trigger_with_catalog_like_cpp(
        session,
        taverns.as_ref(),
        trigger_id,
        entered,
    )
}

pub(crate) async fn check_area_explore_and_outdoor_represented_like_cpp(
    session: &mut WorldSession,
    area_id: u32,
) -> bool {
    let progression =
        crate::handlers::test_support::session_shim_helpers_12::progression_catalogs_for_test_like_cpp(
            session,
        );
    wow_world_instances::check_area_explore_and_outdoor_represented_with_catalogs_like_cpp(
        session,
        &progression,
        area_id,
    )
    .await
}

pub(crate) fn apply_represented_first_login_explored_zones_like_cpp(
    session: &mut WorldSession,
) -> usize {
    let player_bootstrap =
        crate::handlers::test_support::session_shim_helpers_12::player_bootstrap_catalogs_for_test_like_cpp(
            session,
        );
    let (s, mut h) = crate::session::split_instances_mut(session);
    s.apply_represented_first_login_explored_zones_with_catalogs_like_cpp(&mut h, &player_bootstrap)
}

// driver/phase_pass
pub(crate) fn push_pending_packet_for_test_like_cpp(
    session: &mut WorldSession,
    packet: WorldPacket,
) {
    session.core.admission.pending_packets.push_back(packet);
}

#[must_use]
pub(crate) fn pending_packet_count_for_test_like_cpp(session: &WorldSession) -> usize {
    session.core.admission.pending_packets.len()
}

// instances/map_key
pub(crate) fn under_map_damage_events_like_cpp(
    session: &WorldSession,
) -> &[MovementUnderMapDamageEvent] {
    &session.fixtures.movement.under_map_damage_events_like_cpp
}

pub(crate) fn set_taxi_node_map_id_like_cpp(session: &mut WorldSession, node_id: u32, map_id: u16) {
    crate::session::insert_taxi_node_map_id_for_test(session, node_id, map_id);
}

// lifecycle_ops/operations
pub(crate) fn account_mounts_like_cpp(session: &WorldSession) -> &HashMap<i32, u8> {
    &session.fixtures.collections.account_mounts_like_cpp
}

pub(crate) fn represented_at_login_flags_like_cpp(session: &WorldSession) -> u16 {
    wow_world_spell::resolved_represented_at_login_flags_like_cpp(session)
        .expect("test Player persistent-capability owner must resolve")
}

// quest/rewards
pub(crate) fn represented_quest_rewarded_talent_points_like_cpp(
    session: &WorldSession,
) -> Option<u32> {
    let canonical = session
        .core
        .with_owned_player_like_cpp(|player| player.gameplay_state().quest_rewarded_talent_points);
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return Some(
            session
                .quest_state
                .fixture_represented_quest_reward_talent_points_like_cpp()
                .iter()
                .map(|reward| reward.points)
                .sum(),
        );
    }
    canonical
}

pub(crate) fn represented_confirm_barbers_choice_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedConfirmBarbersChoiceLikeCpp] {
    &session
        .fixtures
        .presentation
        .represented_confirm_barbers_choice_requests_like_cpp
}

// spell_state/aura_application
pub(crate) fn apply_aura_with_effect_mask_like_cpp(
    session: &mut WorldSession,
    spell_id: i32,
    caster_guid: ObjectGuid,
    duration_ms: u32,
    aura_flags: u32,
    effect_mask: u32,
) -> Result<(), &'static str> {
    session
        .player_aura_application_cx_like_cpp()
        .apply_aura_with_effect_mask_like_cpp(
            spell_id,
            caster_guid,
            duration_ms,
            aura_flags,
            effect_mask,
        )
}

pub(crate) fn apply_aura_with_effect_mask_for_test_like_cpp(
    session: &mut WorldSession,
    spell_id: i32,
    caster_guid: ObjectGuid,
    duration_ms: u32,
    effect_mask: u32,
) -> Result<(), &'static str> {
    apply_aura_with_effect_mask_like_cpp(
        session,
        spell_id,
        caster_guid,
        duration_ms,
        0x0000_0001,
        effect_mask,
    )
}

// visibility/refresh & visibility/operations
fn visibility_refresh_cx(session: &WorldSession) -> VisibilityRefreshCxLikeCpp<'_> {
    VisibilityRefreshCxLikeCpp {
        access: session.core.visibility_refresh_access_like_cpp(),
        catalogs: &session.catalogs,
        quest_state: &session.quest_state,
        world_entities: &session.world_entities,
        consumer_test: cfg!(test),
    }
}

pub(crate) fn update_visible_gameobjects_like_cpp(session: &WorldSession) -> usize {
    quest_update_visible_gos(session, &visibility_refresh_cx(session))
}

pub(crate) fn update_visible_spell_clicks_like_cpp(session: &WorldSession) -> usize {
    quest_update_visible_spell_clicks(session, &visibility_refresh_cx(session))
}

pub(crate) async fn force_update_visibility_like_cpp(session: &mut WorldSession) {
    let catalogs = crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session);
    wow_world_entities::force_update_visibility_with_catalogs_like_cpp(session, &catalogs).await;
}

pub(crate) use apply_aura_with_effect_mask_for_test_like_cpp as apply_aura_mask;
