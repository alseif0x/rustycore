// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_shim_helpers_4::session_adventure_map_poi_store;
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use crate::handlers::test_support::session_shim_helpers_14 as s14;
use wow_constants::ClientOpcodes;
use wow_packet::WorldPacket;
use wow_world_quest::{QuestQueryHandlerCxLikeCpp, RepresentedPendingQuestSharingLikeCpp};

use crate::session::WorldSession;

async fn dispatch_registered_quest(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered quest handler");
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, pkt).await;
}

pub(crate) async fn req_world_quest_update(session: &mut WorldSession, pkt: WorldPacket) {
    let quest_store = session.catalogs.quests.store.clone();
    let (quest_state, lifecycle, hub) = crate::session::split_quest_state_lifecycle_mut(session);
    QuestQueryHandlerCxLikeCpp::new(hub, quest_store, quest_state, lifecycle, cfg!(test))
        .handle_request_world_quest_update(pkt)
        .await;
}

pub(crate) async fn quest_push_result(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_quest(session, ClientOpcodes::QuestPushResult, pkt).await;
}

pub(crate) async fn quest_log_remove(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_quest(session, ClientOpcodes::QuestLogRemoveQuest, pkt).await;
}

pub(crate) async fn qg_close_quest(session: &mut WorldSession, pkt: WorldPacket) {
    let quest_store = session.catalogs.quests.store.clone();
    let (quest_state, lifecycle, hub) = crate::session::split_quest_state_lifecycle_mut(session);
    QuestQueryHandlerCxLikeCpp::new(hub, quest_store, quest_state, lifecycle, cfg!(test))
        .handle_quest_giver_close_quest(pkt);
}

pub(crate) async fn qg_complete_quest(session: &mut WorldSession, pkt: WorldPacket) {
    wow_world_quest::handle_quest_giver_complete_quest_like_cpp(session, pkt).await;
}

pub(crate) async fn adv_map_start_quest(session: &mut WorldSession, pkt: WorldPacket) {
    let store = session_adventure_map_poi_store(&session)
        .cloned()
        .unwrap_or_else(|| std::sync::Arc::new(wow_data::AdventureMapPoiStore::from_entries([])));
    wow_world_quest::handle_adventure_map_start_quest_with_catalog_like_cpp(
        session,
        store.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) async fn qg_status_query(session: &mut WorldSession, pkt: WorldPacket) {
    let catalogs = s14::handler_catalogs(&session);
    wow_world_quest::handle_quest_giver_status_query_with_catalog_like_cpp(
        session,
        catalogs.quest_info.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) async fn qg_accept_quest(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    wow_world_quest::handle_quest_giver_accept_quest_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) async fn quest_confirm_accept(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    wow_world_quest::handle_quest_confirm_accept_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) async fn qg_request_reward(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    wow_world_quest::handle_quest_giver_request_reward_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) async fn qg_choose_reward(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    wow_world_quest::handle_quest_giver_choose_reward_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) fn clear_pending_quest_share(session: &mut WorldSession) {
    let (state, hub) = crate::session::split_quest_state_mut(session);
    wow_world_quest::clear_represented_pending_quest_sharing_like_cpp(hub, state);
    session.sync_player_registry_state_like_cpp();
}

pub(crate) fn pending_quest_share(
    session: &WorldSession,
) -> Option<RepresentedPendingQuestSharingLikeCpp> {
    let (state, hub) = crate::session::split_quest_state_ref(session);
    wow_world_quest::represented_pending_quest_sharing_like_cpp(hub, state)
}

pub(crate) async fn quest_poi_query(
    session: &mut WorldSession,
    query: wow_packet::packets::query::QuestPoiQuery,
) {
    wow_world_quest::handle_quest_poi_query(session, query).await
}

pub(crate) async fn push_quest_to_party(session: &mut WorldSession, pkt: WorldPacket) {
    wow_world_quest::handle_push_quest_to_party(session, pkt).await
}

pub(crate) fn set_pending_quest_share(
    session: &mut WorldSession,
    sender_guid: wow_core::ObjectGuid,
    quest_id: u32,
) {
    wow_world_quest::set_represented_pending_quest_sharing_like_cpp(session, sender_guid, quest_id)
}

pub(crate) mod quest_handler_test_reexports {
    pub(crate) use crate::session::mailbox::{
        SessionCommand, SetQuestSharingInfoAndSendDetailsCommand,
    };
    pub(crate) use std::{collections::HashMap, sync::Arc};
    pub(crate) use wow_conditions::{
        QUEST_STATUS_COMPLETE_LIKE_CPP, QUEST_STATUS_INCOMPLETE_LIKE_CPP,
    };
    pub(crate) use wow_constants::ItemFlags2;
    pub(crate) use wow_constants::currency::CurrencyGainSourceLikeCpp;
    pub(crate) use wow_constants::unit::NPCFlags1;
    pub(crate) use wow_data::progression_rewards::QUEST_PACKAGE_FILTER_EVERYONE_LIKE_CPP;
    pub(crate) use wow_packet::ServerPacket;
    pub(crate) use wow_packet::packets::quest::{QuestPushResult, quest_push_reason};
    pub(crate) use wow_world_quest::MAX_QUEST_LOG_SIZE_LIKE_CPP;
    pub(crate) use wow_world_quest::{
        QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP, QUEST_FLAGS_SHARABLE_LIKE_CPP,
        QUEST_PUSH_REASON_ALREADY_DONE_LIKE_CPP,
        QUEST_PUSH_REASON_ALREADY_DONE_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_BUSY_LIKE_CPP,
        QUEST_PUSH_REASON_CLASS_LIKE_CPP, QUEST_PUSH_REASON_CLASS_TO_RECIPIENT_LIKE_CPP,
        QUEST_PUSH_REASON_DEAD_LIKE_CPP, QUEST_PUSH_REASON_DEAD_TO_RECIPIENT_LIKE_CPP,
        QUEST_PUSH_REASON_EXPANSION_LIKE_CPP, QUEST_PUSH_REASON_EXPANSION_TO_RECIPIENT_LIKE_CPP,
        QUEST_PUSH_REASON_HIGH_LEVEL_LIKE_CPP, QUEST_PUSH_REASON_HIGH_LEVEL_TO_RECIPIENT_LIKE_CPP,
        QUEST_PUSH_REASON_INVALID_LIKE_CPP, QUEST_PUSH_REASON_INVALID_TO_RECIPIENT_LIKE_CPP,
        QUEST_PUSH_REASON_LOG_FULL_LIKE_CPP, QUEST_PUSH_REASON_LOG_FULL_TO_RECIPIENT_LIKE_CPP,
        QUEST_PUSH_REASON_LOW_FACTION_LIKE_CPP,
        QUEST_PUSH_REASON_LOW_FACTION_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_LOW_LEVEL_LIKE_CPP,
        QUEST_PUSH_REASON_LOW_LEVEL_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_ON_QUEST_LIKE_CPP,
        QUEST_PUSH_REASON_ON_QUEST_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_PREREQUISITE_LIKE_CPP,
        QUEST_PUSH_REASON_PREREQUISITE_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_RACE_LIKE_CPP,
        QUEST_PUSH_REASON_RACE_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_SUCCESS_LIKE_CPP,
    };
    pub(crate) use wow_world_quest::{
        RepresentedPushQuestToPartyOutcomeLikeCpp, RepresentedPushQuestToPartyOutcomeReasonLikeCpp,
        RepresentedQuestCompleteStatusUpdateLikeCpp, RepresentedQuestConfirmAcceptLikeCpp,
        RepresentedQuestConfirmAcceptOutcomeReasonLikeCpp,
        RepresentedQuestPushResultResponseLikeCpp, RepresentedQuestRewardReputationSourceLikeCpp,
    };
}
