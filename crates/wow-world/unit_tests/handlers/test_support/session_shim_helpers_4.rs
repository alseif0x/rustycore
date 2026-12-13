// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use wow_core::ObjectGuid;
use wow_data::AdventureMapPoiStore;
use wow_data::quest::QuestPoolStoreLikeCpp;
use wow_entities::{
    AuraApplicationLikeCpp as AuraApplication,
    PendingSpellCastRequestLikeCpp as RepresentedPendingSpellCastRequestLikeCpp, PetStable,
    PhaseShift, PlayerTeleportStateLikeCpp, SpellCastState,
};
use wow_network::SocketWriteFenceLikeCpp;
use wow_packet::packets::misc::BattlePetErrorCodeLikeCpp;
use wow_packet::packets::movement::JumpInfo;
use wow_progression::{ReputationMgrMutLikeCpp, ReputationMgrRefLikeCpp};
use wow_world_core::session::battle_pet_adapter::RepresentedBattlePetDataLikeCpp;
use wow_world_core::session::movement_protocol::{
    MovementFallDamageEvent, MovementSpeedAckEventLikeCpp, TeleportToOptionsLikeCpp,
    UnitMoveTypeLikeCpp,
};
use wow_world_core::session::{CharacterPetStableRowLikeCpp, GroupInvitePolicyLikeCpp};
use wow_world_social::RepresentedSilencePartyTalkerLikeCpp;

use crate::session::{
    CreatureSpawnCatalogsLikeCpp, RepresentedCreatureAccessLikeCpp, WorldSession,
};

// quest/reset
pub(crate) fn set_quest_pool_store(session: &mut WorldSession, store: Arc<QuestPoolStoreLikeCpp>) {
    session.catalogs.set_quest_pool_store(store)
}

// lifecycle/login
pub(crate) fn try_claim_char_login(session: &mut WorldSession, guid: ObjectGuid) -> bool {
    session.lifecycle.try_claim_character_login_like_cpp(guid)
}

pub(crate) fn release_char_login_claim(session: &mut WorldSession) {
    session.lifecycle.release_character_login_claim_like_cpp()
}

// spell_state/aura_publication
pub(crate) fn visible_aura_slot_for_spell(session: &WorldSession, spell_id: i32) -> Option<u8> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.visible_aura_slot_for_spell_like_cpp(hub, spell_id)
}

pub(crate) fn resolved_player_visible_auras(
    session: &WorldSession,
) -> Option<HashMap<u8, AuraApplication>> {
    crate::session::hub_ref(session).resolved_player_visible_auras_like_cpp()
}

// visibility/operations
pub(crate) fn set_rep_player_phase_shift(
    session: &mut WorldSession,
    phase_shift: PhaseShift,
) -> bool {
    let (state, mut hub) = crate::session::split_visibility_mut(session);
    state.set_represented_player_phase_shift_like_cpp(&mut hub, phase_shift)
}

pub(crate) fn rep_seer_guid(session: &WorldSession) -> Option<ObjectGuid> {
    session.visibility.represented_seer_guid_like_cpp()
}

// instances/map_key
pub(crate) fn set_adventure_map_poi_store(
    session: &mut WorldSession,
    store: Arc<AdventureMapPoiStore>,
) {
    session.catalogs.set_adventure_map_poi_store(store)
}

pub(crate) fn session_adventure_map_poi_store(
    session: &WorldSession,
) -> Option<&Arc<AdventureMapPoiStore>> {
    session.catalogs.adventure_map_poi_store()
}

pub(crate) fn rep_reveal_world_map_overlay_criteria(session: &WorldSession) -> &[u32] {
    session
        .instances
        .represented_reveal_world_map_overlay_criteria_like_cpp()
}

pub(crate) fn player_map_id(session: &WorldSession) -> u16 {
    session.core.player_map_id_like_cpp()
}

// pets/summoning
pub(crate) fn set_rep_pet_stable(session: &mut WorldSession, stable: PetStable) {
    crate::session::hub_mut(session).set_represented_pet_stable_like_cpp(stable)
}

pub(crate) fn rep_pet_stable_current_index(session: &WorldSession) -> Option<u32> {
    crate::session::hub_ref(session).represented_pet_stable_current_index_like_cpp()
}

pub(crate) fn rep_temp_unsummoned_pet_number(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).represented_temporary_unsummoned_pet_number_like_cpp()
}

pub(crate) fn load_rep_pet_stable_rows(
    session: &mut WorldSession,
    summoned_pet_number: u32,
    rows: impl IntoIterator<Item = CharacterPetStableRowLikeCpp>,
) -> usize {
    crate::session::hub_mut(session)
        .load_represented_pet_stable_rows_like_cpp(summoned_pet_number, rows)
}

// player_cast/state
pub(crate) fn active_spell_cast_snapshot(session: &WorldSession) -> Option<SpellCastState> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.active_spell_cast_snapshot_like_cpp(hub)
}

pub(crate) fn pending_spell_cast(
    session: &WorldSession,
) -> Option<RepresentedPendingSpellCastRequestLikeCpp> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.pending_spell_cast_for_test_like_cpp(hub)
}

pub(crate) fn last_spell_cast_time(session: &WorldSession) -> Option<Option<Instant>> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.last_spell_cast_time_like_cpp(hub)
}

// movement/fall
pub(crate) fn fall_damage_events(session: &WorldSession) -> &[MovementFallDamageEvent] {
    session.fixtures.movement.fall_damage_events_like_cpp()
}

pub(crate) fn fall_information(session: &WorldSession) -> (u32, f32) {
    crate::session::hub_ref(session).fall_information_like_cpp()
}

pub(crate) fn player_movement_jump(session: &WorldSession) -> &JumpInfo {
    session.fixtures.movement.player_movement_jump_like_cpp()
}

pub(crate) fn set_player_movement_jump(session: &mut WorldSession, jump: JumpInfo) {
    crate::session::hub_mut(session).set_player_movement_jump_like_cpp(jump)
}

pub(crate) fn set_fall_information(session: &mut WorldSession, time: u32, z: f32) -> bool {
    crate::session::hub_mut(session).set_fall_information_like_cpp(time, z)
}

// social/group
pub(crate) fn group_invite_policy(session: &WorldSession) -> GroupInvitePolicyLikeCpp {
    session.config.group_invite_policy_for_test_like_cpp()
}

pub(crate) fn set_allow_gm_group(session: &mut WorldSession, enabled: bool) {
    session.config.set_allow_gm_group_like_cpp(enabled)
}

pub(crate) fn set_party_level_req(session: &mut WorldSession, level: u32) {
    session.config.set_party_level_req_like_cpp(level)
}

pub(crate) fn rep_subgroup(session: &WorldSession) -> Option<u8> {
    let (state, hub) = crate::session::split_social_ref(session);
    state.represented_subgroup_like_cpp(hub)
}

pub(crate) fn rep_silence_party_talker(
    session: &WorldSession,
) -> &[RepresentedSilencePartyTalkerLikeCpp] {
    session.social.represented_silence_party_talker_like_cpp()
}

// world_entities/spawn
pub(crate) fn creature_spawn_catalogs(session: &WorldSession) -> CreatureSpawnCatalogsLikeCpp {
    let (state, hub) = crate::session::split_world_entities_ref(session);
    state.creature_spawn_catalogs_for_test_like_cpp(hub)
}

pub(crate) fn player_mount_vehicle_despawn_delay_ms(session: &WorldSession) -> i32 {
    let (state, hub) = crate::session::split_world_entities_ref(session);
    state.player_mount_vehicle_despawn_delay_ms_like_cpp(hub)
}

pub(crate) fn db_spawn_phase_shift(
    session: &WorldSession,
    map_id: u16,
    phase_use_flags: u8,
    phase_id: u16,
    phase_group_id: u32,
    terrain_swap_map: i32,
) -> (PhaseShift, i32) {
    session.catalogs.db_spawn_phase_shift_like_cpp(
        map_id,
        phase_use_flags,
        phase_id,
        phase_group_id,
        terrain_swap_map,
    )
}

// progression/reputation
pub(crate) fn set_start_all_reputation(session: &mut WorldSession, enabled: bool) {
    session.catalogs.set_start_all_reputation_like_cpp(enabled)
}

pub(crate) fn start_all_reputation(session: &WorldSession) -> bool {
    session.catalogs.start_all_reputation_like_cpp()
}

pub(crate) fn reputation_mgr(session: &WorldSession) -> ReputationMgrRefLikeCpp<'_> {
    session.fixtures.progression.reputation_mgr_like_cpp()
}

pub(crate) fn reputation_mgr_mut(session: &mut WorldSession) -> ReputationMgrMutLikeCpp<'_> {
    session.fixtures.progression.reputation_mgr_like_cpp_mut()
}

pub(crate) fn with_reputation_mgr<R>(
    session: &WorldSession,
    operation: impl FnOnce(&ReputationMgrRefLikeCpp<'_>) -> R,
) -> Option<R> {
    crate::session::hub_ref(session).with_reputation_mgr_like_cpp(operation)
}

pub(crate) fn mutate_reputation_mgr<R>(
    session: &mut WorldSession,
    operation: impl FnOnce(&mut ReputationMgrMutLikeCpp<'_>) -> R,
) -> Option<R> {
    crate::session::hub_mut(session).mutate_reputation_mgr_like_cpp(operation)
}

// pets/battle_pet_publication
pub(crate) fn add_rep_bpet_packet_info(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    packet_info: RepresentedBattlePetDataLikeCpp,
) {
    session
        .fixtures
        .pets
        .add_represented_battle_pet_packet_info_like_cpp(pet_guid, packet_info)
}

pub(crate) fn send_bpet_updates(
    session: &mut WorldSession,
    pet_guids: &[ObjectGuid],
    pet_added: bool,
) -> usize {
    crate::session::hub_mut(session).send_battle_pet_updates_like_cpp(pet_guids, pet_added)
}

pub(crate) fn rep_bpet_data_updates(session: &WorldSession) -> &[ObjectGuid] {
    session
        .fixtures
        .pets
        .represented_battle_pet_data_updates_like_cpp()
}

pub(crate) fn bpet_send_error(
    session: &mut WorldSession,
    error: BattlePetErrorCodeLikeCpp,
    creature_id: u32,
) {
    crate::session::hub_mut(session).battle_pet_send_error_like_cpp(error, creature_id)
}

pub(crate) fn bpet_update_notify(session: &mut WorldSession, pet_guid: ObjectGuid) -> bool {
    let (lifecycle, hub) = crate::session::split_battle_pet_handler_mut(session);
    wow_world_inventory::BattlePetHandlerCxLikeCpp::new(hub, lifecycle, cfg!(test))
        .battle_pet_update_notify_like_cpp(pet_guid)
}

// movement/transfer
pub(crate) fn set_near_teleport_pending(
    session: &mut WorldSession,
    pending: bool,
    destination: Option<(u16, wow_core::Position)>,
    zone_area: Option<(u32, u32)>,
) -> bool {
    crate::session::hub_mut(session).set_near_teleport_pending_like_cpp(
        pending,
        destination,
        zone_area,
    )
}

pub(crate) fn rep_can_delay_teleport(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_can_delay_teleport_like_cpp()
}

pub(crate) fn rep_has_delayed_teleport(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_has_delayed_teleport_like_cpp()
}

pub(crate) fn rep_delayed_teleport(
    session: &WorldSession,
) -> Option<(u32, wow_core::Position, TeleportToOptionsLikeCpp)> {
    crate::session::hub_ref(session).represented_delayed_teleport_like_cpp()
}

pub(crate) fn player_teleport_state_snapshot(
    session: &WorldSession,
) -> Option<PlayerTeleportStateLikeCpp> {
    crate::session::hub_ref(session).player_teleport_state_snapshot_like_cpp()
}

pub(crate) fn update_player_teleport_state(
    session: &mut WorldSession,
    update: impl FnOnce(&mut PlayerTeleportStateLikeCpp),
) -> bool {
    crate::session::hub_mut(session).update_player_teleport_state_like_cpp(update)
}

pub(crate) fn set_rep_can_delay_teleport(session: &mut WorldSession, can_delay: bool) -> bool {
    crate::session::hub_mut(session).set_represented_can_delay_teleport_like_cpp(can_delay)
}

// npc_interaction
pub(crate) fn player_interaction_trainer_id(session: &WorldSession) -> u32 {
    let (state, hub) = crate::session::split_interaction_ref(session);
    state.player_interaction_trainer_id_like_cpp(hub)
}

pub(crate) fn rep_npc_can_interact_with(
    session: &WorldSession,
    guid: ObjectGuid,
    npc_flags: u32,
    npc_flags2: u32,
) -> Option<RepresentedCreatureAccessLikeCpp> {
    crate::session::hub_ref(session)
        .represented_npc_can_interact_with_like_cpp(guid, npc_flags, npc_flags2)
}

pub(crate) fn set_player_trainer_interaction(
    session: &mut WorldSession,
    source_guid: ObjectGuid,
    trainer_id: u32,
) -> bool {
    let (state, hub) = crate::session::split_interaction(session);
    state.set_player_trainer_interaction_like_cpp(hub, source_guid, trainer_id)
}

pub(crate) fn reset_player_interaction_if_source(
    session: &mut WorldSession,
    source_guid: ObjectGuid,
) -> bool {
    let (state, hub) = crate::session::split_interaction(session);
    state.reset_player_interaction_if_source_like_cpp(hub, source_guid)
}

pub(crate) fn resolved_player_interaction_trainer_id(session: &WorldSession) -> Option<u32> {
    let (state, hub) = crate::session::split_interaction_ref(session);
    state.resolved_player_interaction_trainer_id_like_cpp(hub)
}

pub(crate) fn player_trainer_interaction_matches(
    session: &WorldSession,
    source_guid: ObjectGuid,
    trainer_id: i32,
) -> bool {
    let (state, hub) = crate::session::split_interaction_ref(session);
    state.player_trainer_interaction_matches_like_cpp(hub, source_guid, trainer_id)
}

// connection
pub(crate) fn session_connect_to_key(session: &WorldSession) -> Option<i64> {
    session.core.connect_to_key()
}

pub(crate) fn session_has_connect_to_serial(session: &WorldSession) -> bool {
    session.core.has_connect_to_serial()
}

pub(crate) fn session_is_awaiting_instance_link(session: &WorldSession) -> bool {
    session.core.is_awaiting_instance_link()
}

pub(crate) fn session_has_parked_realm_send_channel(session: &WorldSession) -> bool {
    session.core.has_parked_realm_send_channel()
}

pub(crate) fn set_session_packet_rx(
    session: &mut WorldSession,
    rx: flume::Receiver<wow_packet::WorldPacket>,
) {
    session.core.set_packet_rx(rx)
}

pub(crate) fn install_session_realm_packet_channel(
    session: &mut WorldSession,
    rx: flume::Receiver<wow_packet::WorldPacket>,
) {
    session.core.install_realm_packet_channel(rx)
}

pub(crate) fn install_session_realm_send_channel(
    session: &mut WorldSession,
    tx: flume::Sender<Vec<u8>>,
) {
    session.core.install_realm_send_channel_for_test(tx)
}

pub(crate) fn install_session_realm_send_write_fence(
    session: &mut WorldSession,
    fence: SocketWriteFenceLikeCpp,
) {
    session.core.install_realm_send_write_fence_for_test(fence)
}

pub(crate) async fn wait_instance_send_before_realm_send(session: &WorldSession) -> bool {
    session
        .core
        .wait_for_instance_send_before_realm_send_like_cpp()
        .await
}

pub(crate) async fn wait_realm_send_before_instance_update(session: &WorldSession) -> bool {
    session
        .core
        .wait_for_realm_send_before_instance_update_like_cpp()
        .await
}

// movement/speed
pub(crate) fn resolved_player_move_speed_rate(
    session: &WorldSession,
    move_type: UnitMoveTypeLikeCpp,
) -> Option<f32> {
    crate::session::hub_ref(session).resolved_player_movement_speed_rate_like_cpp(move_type)
}

pub(crate) fn set_player_move_speed_and_notify(
    session: &mut WorldSession,
    move_type: UnitMoveTypeLikeCpp,
    rate: f32,
) {
    crate::session::hub_mut(session)
        .set_player_movement_speed_rate_and_notify_like_cpp(move_type, rate)
}

pub(crate) fn player_move_speed(session: &WorldSession, move_type: UnitMoveTypeLikeCpp) -> f32 {
    crate::session::hub_ref(session).player_movement_speed_like_cpp(move_type)
}

pub(crate) fn set_forced_speed_changes(
    session: &mut WorldSession,
    move_type: UnitMoveTypeLikeCpp,
    count: u8,
) {
    crate::session::hub_mut(session).set_forced_speed_changes_like_cpp(move_type, count)
}

pub(crate) fn forced_speed_changes(session: &WorldSession, move_type: UnitMoveTypeLikeCpp) -> u8 {
    crate::session::hub_ref(session).forced_speed_changes_like_cpp(move_type)
}

pub(crate) fn set_player_move_speed_rate(
    session: &mut WorldSession,
    move_type: UnitMoveTypeLikeCpp,
    rate: f32,
) {
    crate::session::hub_mut(session).set_player_movement_speed_rate_like_cpp(move_type, rate)
}

pub(crate) fn move_speed_ack_events(session: &WorldSession) -> &[MovementSpeedAckEventLikeCpp] {
    session
        .fixtures
        .movement
        .movement_speed_ack_events_like_cpp()
}

pub(crate) fn resolved_forced_speed_changes(
    session: &WorldSession,
    move_type: UnitMoveTypeLikeCpp,
) -> Option<u8> {
    crate::session::hub_ref(session).resolved_forced_speed_changes_like_cpp(move_type)
}
