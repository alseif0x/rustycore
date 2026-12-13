// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use wow_constants::quest::QUEST_OBJECTIVE_PLAYERKILLS_LIKE_CPP;
use wow_constants::{MovementFlag, UnitFlags};
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::{GlyphPropertiesStore, TalentTabStore};
use wow_entities::{PlayerTaxiState, PlayerTransportState, Vehicle};
use wow_packet::packets::misc::MAX_ACTION_BUTTONS;
use wow_packet::packets::movement::TransportInfo;
use wow_world_core::session::MovementTransportMembershipLikeCpp;
use wow_world_core::session::movement_protocol::RepresentedTaxiFlightNodeLikeCpp;
use wow_world_core::session::state::config::GivePlayerXpScriptDispatcherLikeCpp;

use crate::session::{
    RepresentedVehicleBaseMovementLikeCpp, RepresentedVehicleDismissMovementLikeCpp, WorldSession,
};

// taxi/operations
pub(crate) fn mutate_mount_vehicle_kit<R>(
    session: &mut WorldSession,
    update: impl FnOnce(&mut Option<Vehicle>) -> R,
) -> Option<R> {
    crate::session::hub_mut(session).mutate_player_mount_vehicle_kit_like_cpp(update)
}

pub(crate) fn active_transport_server_time(session: &WorldSession) -> i32 {
    crate::session::hub_ref(session).active_player_transport_server_time_like_cpp()
}

pub(crate) fn set_active_transport_server_time(session: &mut WorldSession, value: i32) {
    crate::session::hub_mut(session).set_active_player_transport_server_time_like_cpp(value)
}

pub(crate) fn rep_taxi_benchmark_mode(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_taxi_benchmark_mode_like_cpp()
}

pub(crate) fn replace_player_taxi_state(
    session: &mut WorldSession,
    state: PlayerTaxiState,
) -> bool {
    crate::session::hub_mut(session).replace_player_taxi_state_like_cpp(state)
}

pub(crate) fn mutate_player_taxi_state<R>(
    session: &mut WorldSession,
    f: impl FnOnce(&mut PlayerTaxiState) -> R,
) -> Option<R> {
    crate::session::hub_mut(session).mutate_player_taxi_state_like_cpp(f)
}

pub(crate) fn set_taxi_destinations(session: &mut WorldSession, destinations: Vec<u32>) {
    crate::session::hub_mut(session).set_taxi_destinations_like_cpp(destinations)
}

pub(crate) fn session_taxi_destinations(session: &WorldSession) -> Vec<u32> {
    crate::session::hub_ref(session).taxi_destinations_like_cpp()
}

pub(crate) fn set_taxi_flight_state(
    session: &mut WorldSession,
    current_node: RepresentedTaxiFlightNodeLikeCpp,
    node_after_teleport: Option<RepresentedTaxiFlightNodeLikeCpp>,
) {
    crate::session::hub_mut(session)
        .set_taxi_flight_state_like_cpp(current_node, node_after_teleport)
}

pub(crate) fn set_taxi_cleanup_state(
    session: &mut WorldSession,
    unit_flags: UnitFlags,
    mounted: bool,
) {
    crate::session::hub_mut(session).set_taxi_cleanup_state_like_cpp(unit_flags, mounted)
}

pub(crate) fn taxi_unit_flags(session: &WorldSession) -> UnitFlags {
    crate::session::hub_ref(session).taxi_unit_flags_like_cpp()
}

pub(crate) fn taxi_mounted(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).taxi_mounted_like_cpp()
}

pub(crate) fn set_player_on_transport(session: &mut WorldSession, on_transport: bool) {
    session
        .fixtures
        .vehicles
        .set_player_on_transport_like_cpp(on_transport)
}

pub(crate) fn player_transport_state(
    session: &WorldSession,
) -> Option<Option<PlayerTransportState>> {
    crate::session::hub_ref(session).player_transport_state_like_cpp()
}

pub(crate) fn set_player_vehicle_seat_state(
    session: &mut WorldSession,
    flags: Option<i32>,
    seat_id: Option<u32>,
) -> bool {
    crate::session::hub_mut(session).set_player_vehicle_seat_state_like_cpp(flags, seat_id)
}

pub(crate) fn set_player_transport_info(session: &mut WorldSession, info: Option<TransportInfo>) {
    crate::session::hub_mut(session).set_player_transport_info_like_cpp(info)
}

pub(crate) fn rep_vehicle_seat_can_switch_from(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_current_vehicle_seat_can_switch_from_like_cpp()
}

pub(crate) fn player_mount_vehicle_kit_snapshot(session: &WorldSession) -> Option<Option<Vehicle>> {
    crate::session::hub_ref(session).player_mount_vehicle_kit_snapshot_like_cpp()
}

// persistence/load
pub(crate) fn load_rep_acct_heirlooms(
    session: &mut WorldSession,
    heirloom_rows: impl IntoIterator<Item = (u32, u32)>,
) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_represented_account_heirlooms_like_cpp(&mut hub, heirloom_rows)
}

pub(crate) fn load_rep_acct_toys(
    session: &mut WorldSession,
    toy_rows: impl IntoIterator<Item = (u32, bool, bool)>,
) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_represented_account_toys_like_cpp(&mut hub, toy_rows)
}

pub(crate) fn mark_rep_glyphs_loaded(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.mark_represented_glyphs_loaded_like_cpp(&mut hub)
}

pub(crate) fn load_rep_glyph_row(
    session: &mut WorldSession,
    glyph_properties: &GlyphPropertiesStore,
    talent_group: u8,
    glyph_slot: u8,
    glyph_id: u16,
) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_represented_glyph_row_like_cpp(
        &mut hub,
        glyph_properties,
        talent_group,
        glyph_slot,
        glyph_id,
    )
}

pub(crate) fn apply_loaded_player_flags(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.apply_loaded_player_flags_to_canonical_like_cpp(&mut hub)
}

pub(crate) fn player_skill_records_loaded(session: &WorldSession) -> bool {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.player_skill_records_loaded_like_cpp(hub)
}

pub(crate) fn load_instance_time_restriction_rows(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = (u32, u64)>,
) {
    crate::session::cx_lifecycle(session).load_instance_time_restriction_rows_like_cpp(rows)
}

pub(crate) fn load_rep_talent_row(
    session: &mut WorldSession,
    talent_tabs: &TalentTabStore,
    talent_id: u32,
    rank: u8,
    talent_group: u8,
) -> bool {
    crate::session::hub_mut(session).load_represented_talent_row_like_cpp(
        talent_tabs,
        talent_id,
        rank,
        talent_group,
    )
}

pub(crate) fn mark_rep_cuf_profiles_loaded(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.mark_represented_cuf_profiles_loaded_like_cpp(&mut hub)
}

pub(crate) fn loaded_action_buttons_snapshot(
    session: &WorldSession,
) -> Option<[u32; MAX_ACTION_BUTTONS]> {
    let canonical = session
        .core
        .with_owned_player_like_cpp(|player| {
            player
                .action_buttons_loaded_like_cpp()
                .then(|| player.action_buttons_snapshot_like_cpp())
        })
        .flatten();
    if canonical.is_none()
        && session.core.player_handle_like_cpp.is_none()
        && session
            .fixtures
            .presentation
            .represented_action_buttons_loaded_like_cpp
    {
        return Some(
            session
                .fixtures
                .presentation
                .represented_action_buttons_like_cpp,
        );
    }
    canonical
}

// movement/state
pub(crate) fn player_move_flags(session: &WorldSession) -> MovementFlag {
    crate::session::hub_ref(session).player_movement_flags_like_cpp()
}

pub(crate) fn rep_vehicle_dismiss_moves(
    session: &WorldSession,
) -> &[RepresentedVehicleDismissMovementLikeCpp] {
    session
        .fixtures
        .movement
        .represented_vehicle_dismiss_movements_like_cpp()
}

pub(crate) fn rep_vehicle_base_moves(
    session: &WorldSession,
) -> &[RepresentedVehicleBaseMovementLikeCpp] {
    session
        .fixtures
        .movement
        .represented_vehicle_base_movements_like_cpp()
}

pub(crate) fn player_move_time(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).player_movement_time_like_cpp()
}

pub(crate) fn set_move_force_mod_mag_changes(session: &mut WorldSession, count: u8) {
    crate::session::hub_mut(session).set_movement_force_mod_magnitude_changes_like_cpp(count)
}

pub(crate) fn set_move_force_mod_mag(session: &mut WorldSession, magnitude: f32) {
    crate::session::hub_mut(session).set_movement_force_mod_magnitude_like_cpp(magnitude)
}

pub(crate) fn reconcile_player_transport_membership(
    session: &WorldSession,
    player_guid: ObjectGuid,
    requested_transport_guid: Option<ObjectGuid>,
) -> MovementTransportMembershipLikeCpp {
    crate::session::hub_ref(session)
        .reconcile_player_transport_membership_like_cpp(player_guid, requested_transport_guid)
}

pub(crate) fn set_player_move_time(session: &mut WorldSession, time: u32) {
    crate::session::hub_mut(session).set_player_movement_time_like_cpp(time)
}

pub(crate) fn adjust_client_move_time(session: &WorldSession, time: u32) -> u32 {
    crate::session::hub_ref(session).adjust_client_movement_time_like_cpp(time)
}

pub(crate) fn set_player_move_flags(session: &mut WorldSession, flags: MovementFlag) {
    crate::session::hub_mut(session).set_player_movement_flags_like_cpp(flags)
}

pub(crate) fn set_player_pos(session: &mut WorldSession, position: Position) {
    crate::session::hub_mut(session).set_player_position_like_cpp(position)
}

pub(crate) fn session_player_pos(session: &WorldSession) -> Option<Position> {
    crate::session::hub_ref(session).player_position_like_cpp()
}

pub(crate) fn set_player_map_pos(session: &mut WorldSession, map_id: u16, position: Position) {
    crate::session::hub_mut(session).set_player_map_position_like_cpp(map_id, position)
}

pub(crate) fn player_moved_unit_guid(session: &WorldSession) -> Option<ObjectGuid> {
    crate::session::hub_ref(session).player_moved_unit_guid_like_cpp()
}

pub(crate) fn remove_current_player_from_map(session: &mut WorldSession) -> bool {
    crate::session::hub_mut(session).remove_current_player_from_canonical_current_map_like_cpp()
}

pub(crate) fn remove_session_currency(
    session: &mut WorldSession,
    currency_id: u32,
    amount: u32,
) -> bool {
    let access = session.core.owned_player_currency_access_like_cpp();
    session
        .inventory
        .remove_currency_with_access_like_cpp(&access, currency_id, amount)
}

pub(crate) fn remove_legit_char(session: &mut WorldSession, guid: &ObjectGuid) {
    crate::session::hub_mut(session).remove_legit_character(guid)
}

pub(crate) fn set_rep_mover_fixed_pos_vehicle(session: &mut WorldSession, fixed: bool) {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.set_mover_fixed_position_vehicle_like_cpp(fixed);
        })
        .is_some();
    if canonical || session.core.player_handle_like_cpp.is_none() {
        session
            .fixtures
            .movement
            .represented_mover_fixed_position_vehicle_like_cpp = fixed;
    }
}

pub(crate) fn resolved_move_force_mod_mag(session: &WorldSession) -> Option<f32> {
    let canonical = session
        .core
        .with_owned_player_like_cpp(|player| player.unit().movement_force_mod_magnitude_like_cpp());
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return Some(
            session
                .fixtures
                .movement
                .movement_force_mod_magnitude_like_cpp,
        );
    }
    canonical
}

// progression_adapters
pub(crate) fn set_give_player_xp_dispatcher(
    session: &mut WorldSession,
    dispatcher: GivePlayerXpScriptDispatcherLikeCpp,
) {
    session
        .config
        .set_give_player_xp_script_dispatcher_like_cpp(dispatcher)
}

pub(crate) fn resolved_championing_faction(session: &WorldSession) -> Option<u32> {
    crate::session::hub_ref(session).resolved_championing_faction_like_cpp()
}

pub(crate) fn set_rep_gray_level_override(
    session: &mut WorldSession,
    player_level: u8,
    gray_level: u8,
) {
    crate::session::hub_mut(session)
        .set_represented_gray_level_script_override_like_cpp(player_level, gray_level)
}

pub(crate) fn set_exploration_xp_rate(session: &mut WorldSession, rate: f32) {
    session.config.set_exploration_xp_rate_like_cpp(rate)
}

pub(crate) fn set_min_discovered_scaled_xp_ratio(session: &mut WorldSession, ratio: u32) {
    session
        .config
        .set_min_discovered_scaled_xp_ratio_like_cpp(ratio)
}

pub(crate) fn player_scaling_level_delta(session: &WorldSession) -> i32 {
    crate::session::hub_ref(session).player_scaling_level_delta_like_cpp()
}

pub(crate) fn resolved_player_char_points(session: &WorldSession) -> Option<i32> {
    crate::session::hub_ref(session).resolved_player_character_points_like_cpp()
}

pub(crate) fn session_player_char_points(session: &WorldSession) -> i32 {
    crate::session::hub_ref(session).player_character_points_like_cpp()
}

pub(crate) fn session_player_xp(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).player_xp_like_cpp()
}

pub(crate) fn session_player_next_level_xp(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).player_next_level_xp_like_cpp()
}

pub(crate) fn set_player_next_level_xp(session: &mut WorldSession, xp: u32) -> bool {
    crate::session::hub_mut(session).set_player_next_level_xp_like_cpp(xp)
}

pub(crate) fn resolved_player_next_level_xp(session: &WorldSession) -> Option<u32> {
    crate::session::hub_ref(session).resolved_player_next_level_xp_like_cpp()
}

pub(crate) fn set_session_player_xp(session: &mut WorldSession, xp: u32) -> bool {
    crate::session::hub_mut(session).set_player_xp_like_cpp(xp)
}

pub(crate) fn set_championing_faction(session: &mut WorldSession, faction_id: u32) {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.set_championing_faction_like_cpp(faction_id);
        })
        .is_some();
    if !canonical && session.core.player_handle_like_cpp.is_none() {
        session.fixtures.progression.championing_faction_like_cpp = faction_id;
    }
}

pub(crate) async fn killed_player_credit_with_gen(
    session: &mut WorldSession,
    item_guid_generator: &ObjectGuidGenerator,
    victim_guid: ObjectGuid,
) {
    session
        .quest_objective_operation_like_cpp(
            item_guid_generator,
            crate::session::quest::QuestObjectiveOperationLikeCpp::StoringValue {
                objective_type: QUEST_OBJECTIVE_PLAYERKILLS_LIKE_CPP,
                object_id: 0,
                add_count: 1,
                credit_guid: victim_guid,
            },
        )
        .await;
}

pub(crate) async fn kill_credit_criteria_tree_with_gen(
    session: &mut WorldSession,
    item_guid_generator: &ObjectGuidGenerator,
    criteria_tree_id: u32,
) {
    session
        .quest_objective_operation_like_cpp(
            item_guid_generator,
            crate::session::quest::QuestObjectiveOperationLikeCpp::StoringFlag {
                objective_type: 14,
                object_id: criteria_tree_id as i32,
                add_count: 1,
            },
        )
        .await;
}
