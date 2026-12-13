// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_helpers::{item_guid_gen_for_bridge, item_valuation_catalogs};
use super::session_shim_helpers_4::creature_spawn_catalogs;
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use crate::handlers::test_support::session_shim_helpers_14 as s14;
use std::sync::Arc;

use wow_constants::ClientOpcodes;
use wow_core::{ObjectGuid, Position};
use wow_entities::{BarberChairUseSource, GooberUseSource};
use wow_packet::WorldPacket;
use wow_packet::packets::movement::{
    MoveApplyMovementForceAck, MoveKnockBackAck, MoveRemoveMovementForceAck, MoveTimeSkipped,
    MovementInfo,
};
use wow_packet::packets::vehicle::MoveSetVehicleRecIdAck;
use wow_persistence::{
    PlayerInventoryPersistencePortLikeCpp, PlayerQuestPersistencePortLikeCpp,
    PlayerQuestRewardPersistencePortLikeCpp, VendorTradePersistencePortLikeCpp,
};
use wow_world_application::PlayerHandlerCxLikeCpp;
use wow_world_entities::TravelHandlerCxLikeCpp;
use wow_world_instances::BattlegroundHandlerCxLikeCpp;
use wow_world_inventory::CollectionsHandlerCxLikeCpp;

use crate::session::{MovementUnderMapDamageEvent, WorldSession};

pub(crate) async fn assign_equipment_set_spec(session: &mut WorldSession, pkt: WorldPacket) {
    session
        .build_equipment_sets_handler_cx_like_cpp()
        .handle_assign_equipment_set_spec(pkt);
}

pub(crate) async fn delete_equipment_set(session: &mut WorldSession, pkt: WorldPacket) {
    session
        .build_equipment_sets_handler_cx_like_cpp()
        .handle_delete_equipment_set(pkt);
}

pub(crate) async fn use_equipment_set(session: &mut WorldSession, pkt: WorldPacket) {
    wow_world_inventory::build_equipment_set_use_context_like_cpp(session)
        .handle_use_equipment_set_like_cpp(pkt);
}

pub(crate) async fn game_obj_use(session: &mut WorldSession, pkt: WorldPacket) {
    let catalogs = session
        .catalogs
        .world_query_catalogs_like_cpp()
        .cloned()
        .unwrap_or_default();
    let Some(generator) = item_guid_gen_for_bridge(session) else {
        return;
    };
    let item_valuation = item_valuation_catalogs(session);
    wow_world_entities::handle_game_obj_use_with_catalogs_like_cpp(
        session,
        &catalogs,
        generator.as_ref(),
        &item_valuation,
        pkt,
    )
    .await;
}

pub(crate) fn use_go_goober_state(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    player_guid: ObjectGuid,
    gameobject_entry: u32,
    source: GooberUseSource,
) -> bool {
    wow_world_entities::use_represented_gameobject_goober_state_like_cpp(
        session,
        gameobject_guid,
        player_guid,
        gameobject_entry,
        source,
    )
}

pub(crate) fn record_go_owner_guid(
    session: &mut WorldSession,
    guid: ObjectGuid,
    owner_guid: ObjectGuid,
) {
    wow_world_entities::record_represented_gameobject_owner_guid_like_cpp(session, guid, owner_guid)
}

pub(crate) fn use_go_barber_chair(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    player_guid: ObjectGuid,
    gameobject_position: Position,
    source: BarberChairUseSource,
) -> bool {
    wow_world_entities::use_represented_gameobject_barber_chair_like_cpp(
        session,
        gameobject_guid,
        player_guid,
        gameobject_position,
        source,
    )
}

pub(crate) async fn set_difficulty_id(session: &mut WorldSession, pkt: WorldPacket) {
    let mut cx = session.build_instance_difficulty_handler_cx_like_cpp();
    wow_world_instances::handle_set_difficulty_id_like_cpp(&mut cx, pkt).await;
}

pub(crate) async fn toggle_difficulty(session: &mut WorldSession, pkt: WorldPacket) {
    let mut cx = session.build_instance_difficulty_handler_cx_like_cpp();
    wow_world_instances::handle_toggle_difficulty_like_cpp(&mut cx, pkt).await;
}

pub(crate) async fn set_dungeon_difficulty(session: &mut WorldSession, pkt: WorldPacket) {
    let mut cx = session.build_instance_difficulty_handler_cx_like_cpp();
    wow_world_instances::handle_set_dungeon_difficulty_like_cpp(&mut cx, pkt).await;
}

pub(crate) async fn set_raid_difficulty(session: &mut WorldSession, pkt: WorldPacket) {
    let mut cx = session.build_instance_difficulty_handler_cx_like_cpp();
    wow_world_instances::handle_set_raid_difficulty_like_cpp(&mut cx, pkt).await;
}

fn travel_test_cx(session: &mut WorldSession) -> TravelHandlerCxLikeCpp<'_> {
    let (lifecycle, hub) = crate::session::split_lifecycle_mut(session);
    TravelHandlerCxLikeCpp::new(hub, lifecycle)
}

pub(crate) async fn suspend_token_response(session: &mut WorldSession, pkt: WorldPacket) {
    travel_test_cx(session)
        .handle_suspend_token_response(pkt)
        .await;
}

pub(crate) async fn update_area_trigger_visual(session: &mut WorldSession, pkt: WorldPacket) {
    travel_test_cx(session)
        .handle_update_area_trigger_visual(pkt)
        .await;
}

pub(crate) async fn set_taxi_benchmark_mode(session: &mut WorldSession, pkt: WorldPacket) {
    let changed = travel_test_cx(session)
        .handle_set_taxi_benchmark_mode(pkt)
        .await;
    if changed {
        session.sync_player_registry_state_like_cpp();
    }
}

pub(crate) fn set_vendor_trade_port(
    session: &mut WorldSession,
    port: Arc<dyn VendorTradePersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_vendor_trade_persistence_port_like_cpp(port)
}

pub(crate) fn set_player_inventory_port(
    session: &mut WorldSession,
    port: Arc<dyn PlayerInventoryPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_player_inventory_persistence_port_like_cpp(port)
}

pub(crate) fn set_player_quest_port(
    session: &mut WorldSession,
    port: Arc<dyn PlayerQuestPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_player_quest_persistence_port_like_cpp(port)
}

pub(crate) fn set_player_quest_reward_port(
    session: &mut WorldSession,
    port: Arc<dyn PlayerQuestRewardPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_player_quest_reward_persistence_port_like_cpp(port)
}

fn battleground_test_cx(session: &mut WorldSession) -> BattlegroundHandlerCxLikeCpp<'_> {
    let (world_entities, instances, social, hub) = crate::session::split_battleground_mut(session);
    BattlegroundHandlerCxLikeCpp::new(hub, world_entities, instances, social, cfg!(test))
}

pub(crate) fn apply_toggle_pvp(session: &mut WorldSession) {
    let changed = battleground_test_cx(session).apply_toggle_pvp_like_cpp();
    if changed {
        session.sync_player_registry_state_like_cpp();
    }
}

pub(crate) fn apply_set_pvp(session: &mut WorldSession, enable_pvp: bool) {
    let changed = battleground_test_cx(session).apply_set_pvp_like_cpp(enable_pvp);
    if changed {
        session.sync_player_registry_state_like_cpp();
    }
}

pub(crate) async fn area_spirit_healer_query(session: &mut WorldSession, pkt: WorldPacket) {
    battleground_test_cx(session)
        .handle_area_spirit_healer_query(pkt)
        .await;
}

pub(crate) async fn area_spirit_healer_queue(session: &mut WorldSession, pkt: WorldPacket) {
    battleground_test_cx(session)
        .handle_area_spirit_healer_queue(pkt)
        .await;
}

pub(crate) async fn battlemaster_hello(session: &mut WorldSession, pkt: WorldPacket) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::BattlemasterHello)
        .expect("registered battleground handler");
    let catalogs = s14::handler_catalogs(&session);
    (entry.handler)(session, &catalogs, pkt).await;
}

fn collections_test_cx(session: &mut WorldSession) -> CollectionsHandlerCxLikeCpp<'_> {
    let (inventory, hub) = crate::session::split_inventory_mut(session);
    CollectionsHandlerCxLikeCpp::new(hub, inventory)
}

pub(crate) async fn collection_item_set_favorite(session: &mut WorldSession, pkt: WorldPacket) {
    collections_test_cx(session)
        .handle_collection_item_set_favorite(pkt)
        .await;
}

pub(crate) async fn mount_set_favorite(session: &mut WorldSession, pkt: WorldPacket) {
    collections_test_cx(session)
        .handle_mount_set_favorite(pkt)
        .await;
}

pub(crate) async fn mount_special_anim(session: &mut WorldSession, pkt: WorldPacket) {
    collections_test_cx(session)
        .handle_mount_special_anim(pkt)
        .await;
}

pub(crate) async fn mount_clear_fanfare(session: &mut WorldSession, pkt: WorldPacket) {
    collections_test_cx(session)
        .handle_mount_clear_fanfare(pkt)
        .await;
}

pub(crate) async fn toy_clear_fanfare(session: &mut WorldSession, pkt: WorldPacket) {
    collections_test_cx(session)
        .handle_toy_clear_fanfare(pkt)
        .await;
}

fn player_test_cx(session: &mut WorldSession) -> PlayerHandlerCxLikeCpp<'_> {
    let (quest_state, inventory, lifecycle, visibility, instances, hub) =
        crate::session::split_player_handler_states_mut(session);
    PlayerHandlerCxLikeCpp::new(
        hub,
        quest_state,
        inventory,
        lifecycle,
        visibility,
        instances,
    )
}

pub(crate) async fn far_sight(session: &mut WorldSession, pkt: WorldPacket) {
    player_test_cx(session).handle_far_sight(pkt).await;
    let catalogs = creature_spawn_catalogs(&session);
    wow_world_entities::force_update_visibility_with_catalogs_like_cpp(session, &catalogs).await;
}

pub(crate) async fn query_next_mail_time(session: &mut WorldSession) {
    player_test_cx(session).handle_query_next_mail_time().await;
}

pub(crate) async fn set_action_button(session: &mut WorldSession, pkt: WorldPacket) {
    player_test_cx(session).handle_set_action_button(pkt).await;
}

pub(crate) async fn set_title(session: &mut WorldSession, pkt: WorldPacket) {
    player_test_cx(session).handle_set_title(pkt).await;
}

pub(crate) async fn stand_state_change(session: &mut WorldSession, pkt: WorldPacket) {
    if let Some(intent) = player_test_cx(session).handle_stand_state_change(pkt).await {
        let _ = wow_world_application::apply_represented_live_intent_like_cpp(session, intent);
    }
}

async fn dispatch_registered_movement(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered movement handler");
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, pkt).await;
}

pub(crate) async fn move_time_skipped(session: &mut WorldSession, pkt: MoveTimeSkipped) {
    let mut wire = WorldPacket::new_empty();
    wire.write_packed_guid(&pkt.mover_guid);
    wire.write_uint32(pkt.time_skipped);
    dispatch_registered_movement(session, ClientOpcodes::MoveTimeSkipped, wire).await;
}

pub(crate) async fn move_set_vehicle_rec_id_ack(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: MoveSetVehicleRecIdAck,
) {
    let mut wire = WorldPacket::new_empty();
    pkt.data.status.write(&mut wire);
    wire.write_int32(pkt.data.ack_index);
    wire.write_int32(pkt.vehicle_rec_id);
    dispatch_registered_movement(session, opcode, wire).await;
}

pub(crate) async fn move_knock_back_ack(session: &mut WorldSession, pkt: MoveKnockBackAck) {
    let mut wire = WorldPacket::new_empty();
    pkt.ack.status.write(&mut wire);
    wire.write_int32(pkt.ack.ack_index);
    wire.write_bit(pkt.speeds.is_some());
    if let Some(speeds) = &pkt.speeds {
        wire.write_float(speeds.horz_speed);
        wire.write_float(speeds.vert_speed);
    }
    wire.flush_bits();
    dispatch_registered_movement(session, ClientOpcodes::MoveKnockBackAck, wire).await;
}

pub(crate) async fn move_apply_movement_force_ack(
    session: &mut WorldSession,
    pkt: MoveApplyMovementForceAck,
) {
    let mut wire = WorldPacket::new_empty();
    pkt.ack.status.write(&mut wire);
    wire.write_int32(pkt.ack.ack_index);
    pkt.force.write(&mut wire);
    dispatch_registered_movement(session, ClientOpcodes::MoveApplyMovementForceAck, wire).await;
}

pub(crate) async fn move_remove_movement_force_ack(
    session: &mut WorldSession,
    pkt: MoveRemoveMovementForceAck,
) {
    let mut wire = WorldPacket::new_empty();
    pkt.ack.status.write(&mut wire);
    wire.write_int32(pkt.ack.ack_index);
    wire.write_packed_guid(&pkt.id);
    dispatch_registered_movement(session, ClientOpcodes::MoveRemoveMovementForceAck, wire).await;
}

pub(crate) async fn under_map_damage(
    session: &mut WorldSession,
    movement_info: &MovementInfo,
) -> Option<MovementUnderMapDamageEvent> {
    let item_guid_generator = s12::id_gens(&session).item;
    wow_world_entities::handle_under_map_like_cpp(
        session,
        movement_info,
        &Default::default(),
        item_guid_generator.as_ref(),
    )
    .await
}
