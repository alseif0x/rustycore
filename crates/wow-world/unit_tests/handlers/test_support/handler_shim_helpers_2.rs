// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_helpers::{
    bpet_modify_name_durable, item_guid_gen_for_bridge, item_valuation_catalogs,
};
use super::session_helpers::{bpet_remove_pet_durable, bpet_selection_store};
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use crate::handlers::test_support::session_shim_helpers_14 as s14;
use std::sync::Arc;

use tracing::warn;
use wow_constants::ClientOpcodes;
use wow_core::{GameTime, ObjectGuid};
use wow_data::BattlemasterListStore;
use wow_entities::{GameObjectLootSource, GatheringNodeUseSource};
use wow_loot::{CreatureLoot, LootClaimLease, LootEntry, OwnedLootAuthority, OwnedLootSnapshot};
use wow_packet::WorldPacket;
use wow_packet::packets::chat::ChatMsg;
use wow_packet::packets::loot::LootResponse;
use wow_packet::packets::misc::{BattlePetDeletePet, BattlePetModifyName};
use wow_packet::packets::update::PlayerStatChanges;
use wow_world_application::PreparedBattlePetTrainerOfferLikeCpp;
use wow_world_entities::GameObjectHandlerCxLikeCpp;
use wow_world_instances::DungeonFindingHandlerCxLikeCpp;
use wow_world_inventory::{BattlePetPurchaseExecutionLikeCpp, BattlePetPurchaseRecoveryLikeCpp};
use wow_world_loot::storage_plans::LootItemClaimCommitContextLikeCpp;
use wow_world_loot_ops::RepresentedGameObjectLootInstallObservationLikeCpp;

use crate::session::{ExclusivePlayerMoneyPersistenceLikeCpp, WorldSession};

pub(crate) async fn exec_battle_pet_purchase(
    session: &mut WorldSession,
    money_persistence: ExclusivePlayerMoneyPersistenceLikeCpp,
    trainer_guid: ObjectGuid,
    trainer_id: u32,
    offer: PreparedBattlePetTrainerOfferLikeCpp,
) -> BattlePetPurchaseExecutionLikeCpp {
    let generators = s12::id_gens(&session);
    let battle_pet_selection_store = bpet_selection_store(session).cloned().unwrap_or_default();
    wow_world_inventory::execute_battle_pet_trainer_purchase_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        battle_pet_selection_store.as_ref(),
        money_persistence,
        trainer_guid,
        trainer_id,
        offer,
    )
    .await
}

pub(crate) async fn recover_battle_pet_purchases(
    session: &mut WorldSession,
) -> Option<BattlePetPurchaseRecoveryLikeCpp> {
    let generators = s12::id_gens(&session);
    wow_world_inventory::recover_battle_pet_trainer_purchases_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
    )
    .await
}

fn battlemaster_list_catalog_for_test(session: &WorldSession) -> Arc<BattlemasterListStore> {
    s12::battlemaster_list_store_for_test_like_cpp(&session)
        .cloned()
        .unwrap_or_else(|| Arc::new(BattlemasterListStore::from_entries([])))
}

pub(crate) async fn join_skirmish(session: &mut WorldSession, pkt: WorldPacket) {
    let catalog = battlemaster_list_catalog_for_test(session);
    wow_world_social::handle_battlemaster_join_skirmish_with_catalog_like_cpp(
        session,
        catalog.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) fn notify_loot_item_removed_from_snapshot(
    session: &mut WorldSession,
    owner_guid: ObjectGuid,
    authority: Option<&OwnedLootAuthority>,
    snapshot: &OwnedLootSnapshot,
    loot_list_id: u8,
) {
    let (state, mut hub) = crate::session::split_loot_mut(session);
    state.represented_notify_loot_item_removed_from_snapshot_like_cpp(
        &mut hub,
        owner_guid,
        authority,
        snapshot,
        loot_list_id,
    )
}

pub(crate) fn send_loot_error(
    session: &WorldSession,
    loot_obj: ObjectGuid,
    owner: ObjectGuid,
    error: u8,
) {
    let (state, hub) = crate::session::split_loot_ref(session);
    state.send_loot_error_like_cpp(hub, loot_obj, owner, error)
}

pub(crate) async fn open_go_chest(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    source: GameObjectLootSource,
) {
    let template_money = session
        .catalogs
        .world_query_catalogs_like_cpp()
        .and_then(|catalogs| catalogs.gameobject.get(gameobject_guid.entry()))
        .map(|row| (row.min_money, row.max_money))
        .unwrap_or((0, 0));
    let generators = s12::id_gens(&session);
    let item_valuation = item_valuation_catalogs(session);
    wow_world_loot_ops::open_represented_gameobject_chest_with_template_money_like_cpp(
        session,
        generators.item.as_ref(),
        &item_valuation,
        gameobject_guid,
        source,
        template_money,
    )
    .await;
}

pub(crate) async fn gen_go_chest_loot(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    player_guid: ObjectGuid,
    source: GameObjectLootSource,
    allowed_looters: &[ObjectGuid],
) -> Option<CreatureLoot> {
    let template_money = session
        .catalogs
        .world_query_catalogs_like_cpp()
        .and_then(|catalogs| catalogs.gameobject.get(gameobject_guid.entry()))
        .map(|row| (row.min_money, row.max_money))
        .unwrap_or((0, 0));
    wow_world_loot_ops::generate_represented_gameobject_chest_loot_with_template_money_like_cpp(
        session,
        gameobject_guid,
        player_guid,
        source,
        allowed_looters,
        template_money,
    )
    .await
}

pub(crate) fn go_loot_install_obs(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
) -> Option<RepresentedGameObjectLootInstallObservationLikeCpp> {
    wow_world_loot_ops::represented_gameobject_loot_install_observation_like_cpp(
        session,
        gameobject_guid,
    )
}

pub(crate) fn upsert_personal_go_loot_auth(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    player_guid: ObjectGuid,
    loot: CreatureLoot,
    replace: bool,
) -> Option<()> {
    let observation = wow_world_loot_ops::represented_gameobject_loot_install_observation_like_cpp(
        session,
        gameobject_guid,
    )?;
    wow_world_loot_ops::upsert_represented_personal_gameobject_loot_authority_if_observed_like_cpp(
        session,
        gameobject_guid,
        player_guid,
        loot,
        replace,
        &observation,
    )
}

pub(crate) async fn handle_battle_pet_delete(session: &mut WorldSession, mut pkt: WorldPacket) {
    let request = match BattlePetDeletePet::read_like_cpp(&mut pkt) {
        Ok(request) => request,
        Err(error) => {
            warn!(
                account = session.core.account_id,
                "BattlePetDeletePet parse failed: {error}"
            );
            return;
        }
    };

    bpet_remove_pet_durable(session, request.pet_guid).await;
}

pub(crate) async fn handle_battle_pet_modify_name(
    session: &mut WorldSession,
    mut pkt: WorldPacket,
) {
    let request = match BattlePetModifyName::read_like_cpp(&mut pkt) {
        Ok(request) => request,
        Err(error) => {
            warn!(
                account = session.core.account_id,
                "BattlePetModifyName parse failed: {error}"
            );
            return;
        }
    };

    let timestamp = i64::try_from(GameTime::now().as_secs()).unwrap_or(i64::MAX);
    let _ = bpet_modify_name_durable(
        session,
        request.pet_guid,
        request.name,
        request.declined_names,
        timestamp,
    )
    .await;
}

async fn dispatch_registered_npc_handler(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered NPC handler");
    let catalogs = s14::handler_catalogs(&session);
    (entry.handler)(session, &catalogs, pkt).await;
}

pub(crate) async fn spirit_healer_activate(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_npc_handler(session, ClientOpcodes::SpiritHealerActivate, pkt).await;
}

pub(crate) async fn req_stabled_pets(session: &mut WorldSession, pkt: WorldPacket) {
    dispatch_registered_npc_handler(session, ClientOpcodes::RequestStabledPets, pkt).await;
}

pub(crate) fn player_stat_changes(
    session: &mut WorldSession,
) -> Option<(ObjectGuid, PlayerStatChanges)> {
    session
        .stats_application_cx_like_cpp()
        .player_stat_changes_like_cpp()
}

pub(crate) fn player_stat_changes_with_item_bonuses(
    session: &mut WorldSession,
    include_represented_item_bonuses: bool,
) -> Option<(ObjectGuid, PlayerStatChanges)> {
    session
        .stats_application_cx_like_cpp()
        .player_stat_changes_with_represented_item_bonuses_like_cpp(
            include_represented_item_bonuses,
        )
}

pub(crate) fn send_level_up_stat_update(session: &mut WorldSession) {
    session
        .stats_application_cx_like_cpp()
        .send_level_up_stat_update_like_cpp();
}

pub(crate) async fn chat_message(session: &mut WorldSession, pkt: WorldPacket, msg_type: ChatMsg) {
    let chat_policy = s12::chat_policy_catalogs_for_test_like_cpp(&session);
    let (social, hub, module_hooks) = crate::session::split_social_with_module_hooks_mut(session);
    wow_world_social::ChatHandlerCxLikeCpp::new(hub, social, &chat_policy, module_hooks)
        .handle_chat_message_with_policy_like_cpp(pkt, msg_type)
        .await;
}

pub(crate) async fn chat_whisper(session: &mut WorldSession, pkt: WorldPacket) {
    let chat_policy = s12::chat_policy_catalogs_for_test_like_cpp(&session);
    let (social, hub, module_hooks) = crate::session::split_social_with_module_hooks_mut(session);
    wow_world_social::ChatHandlerCxLikeCpp::new(hub, social, &chat_policy, module_hooks)
        .handle_chat_whisper_with_policy_like_cpp(pkt)
        .await;
}

pub(crate) async fn chat_emote(session: &mut WorldSession, pkt: WorldPacket) {
    let chat_policy = s12::chat_policy_catalogs_for_test_like_cpp(&session);
    let (social, hub, module_hooks) = crate::session::split_social_with_module_hooks_mut(session);
    wow_world_social::ChatHandlerCxLikeCpp::new(hub, social, &chat_policy, module_hooks)
        .handle_chat_emote_with_policy_like_cpp(pkt)
        .await;
}

fn dungeon_finding_test_cx(session: &mut WorldSession) -> DungeonFindingHandlerCxLikeCpp<'_> {
    DungeonFindingHandlerCxLikeCpp::new(crate::session::hub_mut(session))
}

pub(crate) async fn req_lfg_list_blacklist(session: &mut WorldSession, pkt: WorldPacket) {
    dungeon_finding_test_cx(session)
        .handle_request_lfg_list_blacklist(pkt)
        .await;
}

pub(crate) async fn lfg_list_get_status(session: &mut WorldSession, pkt: WorldPacket) {
    dungeon_finding_test_cx(session)
        .handle_lfg_list_get_status(pkt)
        .await;
}

fn gameobject_test_cx(session: &mut WorldSession) -> GameObjectHandlerCxLikeCpp<'_> {
    let (interaction, world_entities, hub) =
        crate::session::split_interaction_world_entities_mut(session);
    GameObjectHandlerCxLikeCpp::new(hub, interaction, world_entities)
}

pub(crate) async fn close_interaction(session: &mut WorldSession, pkt: WorldPacket) {
    gameobject_test_cx(session)
        .handle_close_interaction(pkt)
        .await;
}

pub(crate) async fn game_obj_report_use(session: &mut WorldSession, pkt: WorldPacket) {
    gameobject_test_cx(session)
        .handle_game_obj_report_use(pkt)
        .await;
}

pub(crate) fn send_pending_raid_lock(
    session: &mut WorldSession,
    instance_id: u32,
    completed_mask: u32,
    extending: bool,
    warning_only: bool,
) {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.send_pending_raid_lock_like_cpp(
        &mut hub,
        instance_id,
        completed_mask,
        extending,
        warning_only,
    )
}

pub(crate) async fn req_raid_info(session: &mut WorldSession, pkt: WorldPacket) {
    let mut cx = session.build_instance_raid_info_handler_cx_like_cpp();
    wow_world_instances::handle_request_raid_info_like_cpp(&mut cx, pkt).await;
}

pub(crate) async fn instance_lock_response(session: &mut WorldSession, pkt: WorldPacket) {
    let mut cx = session.build_instance_lock_operations_handler_cx_like_cpp();
    if wow_world_instances::handle_instance_lock_response_like_cpp(&mut cx, pkt).await
        == wow_world_instances::InstanceLockResponseOutcomeLikeCpp::Declined
    {
        wow_world_instances::InstancesHandlerHostLikeCpp::repop_after_declining_bind(
            session,
            &crate::session::SessionHandlerCatalogsLikeCpp::default(),
        )
        .await;
    }
}

pub(crate) fn on_loot_opened(
    session: &mut WorldSession,
    owner_guid: ObjectGuid,
    player_guid: ObjectGuid,
    response: LootResponse,
) {
    let item_valuation = item_valuation_catalogs(session);
    wow_world_loot_ops::represented_on_loot_opened_with_catalogs_like_cpp(
        session,
        &item_valuation,
        owner_guid,
        player_guid,
        response,
    );
}

pub(crate) async fn store_direct_loot_item(
    session: &mut WorldSession,
    loot_entry: &LootEntry,
    dungeon_encounter_id: u32,
) -> bool {
    let Some(generator) = item_guid_gen_for_bridge(session) else {
        return false;
    };
    wow_world_loot_ops::store_direct_loot_item_with_generator_like_cpp(
        session,
        generator.as_ref(),
        loot_entry,
        dungeon_encounter_id,
    )
    .await
}

pub(crate) async fn store_direct_disenchant_batch(
    session: &mut WorldSession,
    loot_entries: &[LootEntry],
    dungeon_encounter_id: u32,
    claim: Option<&LootClaimLease>,
    claim_commit_context: Option<LootItemClaimCommitContextLikeCpp>,
) -> bool {
    let Some(generator) = item_guid_gen_for_bridge(session) else {
        return false;
    };
    wow_world_loot_ops::store_direct_disenchant_batch_with_generator_like_cpp(
        session,
        generator.as_ref(),
        loot_entries,
        dungeon_encounter_id,
        claim,
        claim_commit_context,
    )
    .await
}

pub(crate) async fn open_fishing_hole(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    gameobject_entry: u32,
    loot_id: u32,
) {
    let item_valuation = item_valuation_catalogs(session);
    wow_world_loot_ops::open_represented_fishing_hole_with_catalogs_like_cpp(
        session,
        &item_valuation,
        gameobject_guid,
        gameobject_entry,
        loot_id,
    )
    .await;
}

pub(crate) async fn open_fishing_node_loot(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    area_id: u32,
    junk: bool,
) {
    let item_valuation = item_valuation_catalogs(session);
    wow_world_loot_ops::open_represented_fishing_node_loot_with_catalogs_like_cpp(
        session,
        &item_valuation,
        gameobject_guid,
        area_id,
        junk,
    )
    .await;
}

pub(crate) async fn open_gathering_node(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    gameobject_entry: u32,
    source: GatheringNodeUseSource,
) {
    let item_valuation = item_valuation_catalogs(session);
    wow_world_loot_ops::open_represented_gathering_node_with_catalogs_like_cpp(
        session,
        &item_valuation,
        gameobject_guid,
        gameobject_entry,
        source,
    )
    .await;
}
