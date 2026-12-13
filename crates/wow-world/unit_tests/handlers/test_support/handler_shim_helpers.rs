// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_helpers::{equip_set_guid_gen, remove_rep_mod_speed_no_control_auras};
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use tracing::warn;
use wow_core::ObjectGuid;
use wow_entities::GameObjectLootSource;
use wow_loot::{LootClaimLease, LootEntry};
use wow_packet::packets::item::CancelTempEnchantment;
use wow_packet::packets::misc::{ChangeBankBagSlotFlag, PortGraveyard};
use wow_packet::packets::party::ClearRaidMarker;
use wow_packet::packets::query::ItemTextQuery;
use wow_packet::packets::spell::CancelModSpeedNoControlAuras;
use wow_packet::packets::talent::LearnTalents;
use wow_packet::{ClientPacket, WorldPacket};
use wow_social::group::GroupPersistenceIntentLikeCpp;
use wow_world_entities::CombatHandlerCxLikeCpp;
use wow_world_lifecycle::SupportHandlerCxLikeCpp;
use wow_world_social::group_fanout::{
    connected_group_member_txs_like_cpp, current_group_guid_like_cpp,
    raid_markers_changed_like_cpp, send_group_packet_bytes_like_cpp,
};

use crate::handlers::quest::PlayerQuestStatus;
use crate::session::WorldSession;

pub(crate) async fn cal_get_num_pending(session: &mut WorldSession, pkt: WorldPacket) {
    session
        .build_calendar_handler_cx_like_cpp()
        .handle_calendar_get_num_pending(pkt)
        .await;
}

pub(crate) async fn change_bank_bag_slot_flag(
    session: &mut WorldSession,
    packet: ChangeBankBagSlotFlag,
) {
    session
        .build_bank_slot_flag_handler_cx_like_cpp()
        .change_bank_bag_slot_flag_like_cpp(packet);
}

pub(crate) async fn save_equipment_set(session: &mut WorldSession, pkt: WorldPacket) {
    let Some(generator) = equip_set_guid_gen(session) else {
        return;
    };
    session
        .build_equipment_sets_save_handler_cx_like_cpp(generator.as_ref())
        .handle_save_equipment_set(pkt);
}

pub(crate) async fn cancel_temp_enchant(session: &mut WorldSession, cancel: CancelTempEnchantment) {
    session
        .build_item_enchantment_handler_cx_like_cpp()
        .cancel_temp_enchantment_like_cpp(cancel);
}

pub(crate) async fn item_text_query(session: &mut WorldSession, query: ItemTextQuery) {
    session
        .build_item_text_query_handler_cx_like_cpp()
        .handle_item_text_query(query);
}

pub(crate) fn level_up_stat_deltas(
    session: &mut WorldSession,
    new_level: u8,
) -> Option<(i32, [i32; 5])> {
    session
        .stats_application_cx_like_cpp()
        .level_up_stat_deltas_like_cpp(new_level)
}

pub(crate) async fn text_emote(session: &mut WorldSession, pkt: WorldPacket) {
    let emotes_text = s12::emotes_text_store_for_test_like_cpp(&session)
        .cloned()
        .unwrap_or_else(|| std::sync::Arc::new(wow_data::EmotesTextStore::from_entries([])));
    let emotes = s12::emotes_store_for_test_like_cpp(&session)
        .cloned()
        .unwrap_or_else(|| std::sync::Arc::new(wow_data::EmotesStore::from_entries([])));
    let chat_policy = s12::chat_policy_catalogs_for_test_like_cpp(&session);
    wow_world_social::handle_text_emote_with_catalogs_like_cpp(
        session,
        emotes_text.as_ref(),
        emotes.as_ref(),
        &chat_policy,
        pkt,
    )
    .await;
}

pub(crate) async fn attack_stop(session: &mut WorldSession, pkt: WorldPacket) {
    CombatHandlerCxLikeCpp::new(crate::session::hub_mut(session))
        .handle_attack_stop(pkt)
        .await;
}

pub(crate) async fn df_get_system_info(session: &mut WorldSession, pkt: WorldPacket) {
    let store = session
        .catalogs
        .lfg_dungeon_store_like_cpp()
        .cloned()
        .unwrap_or_default();
    wow_world_social::handle_df_get_system_info_with_catalog_like_cpp(session, store.as_ref(), pkt)
        .await;
}

pub(crate) async fn try_port_graveyard(session: &mut WorldSession, mut pkt: WorldPacket) -> bool {
    if PortGraveyard::read(&mut pkt).is_err() {
        return false;
    }
    if crate::session::hub_ref(session).resolved_player_is_alive_like_cpp() != Some(false)
        || !crate::session::hub_ref(session).player_has_ghost_flag_like_cpp()
    {
        return true;
    }
    session.fixtures.combat.represented_repop_at_graveyard_count = session
        .fixtures
        .combat
        .represented_repop_at_graveyard_count
        .saturating_add(1);
    true
}

pub(crate) async fn persist_group_intents(
    session: &WorldSession,
    group_guid: u64,
    intents: Vec<GroupPersistenceIntentLikeCpp>,
) {
    session
        .lifecycle
        .persist_group_intents_like_cpp(group_guid, intents)
        .await
}

pub(crate) async fn clear_raid_marker(session: &mut WorldSession, mut pkt: WorldPacket) {
    let clear = match ClearRaidMarker::read(&mut pkt) {
        Ok(clear) => clear,
        Err(e) => {
            warn!("Bad ClearRaidMarker: {e}");
            return;
        }
    };
    let Some(sender_guid) = session.player_guid() else {
        return;
    };
    let Some(group_reg) = session.group_registry().map(std::sync::Arc::clone) else {
        return;
    };
    let Some(registry) = session.player_registry().map(std::sync::Arc::clone) else {
        return;
    };
    let Some(group_guid) = current_group_guid_like_cpp(
        &group_reg,
        wow_world_instances::group_membership::resolved_group_guid_like_cpp(session),
        sender_guid,
        None,
    ) else {
        return;
    };
    let Ok(outcome) =
        group_reg.delete_raid_marker_transition_like_cpp(group_guid, sender_guid, clear.marker_id)
    else {
        return;
    };
    let bytes = raid_markers_changed_like_cpp(&outcome.group);
    let recipients = connected_group_member_txs_like_cpp(&outcome.group, &registry);
    send_group_packet_bytes_like_cpp(&registry, bytes, &recipients);
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn req_remote_master_loot_give(
    session: &WorldSession,
    target: ObjectGuid,
    owner_guid: ObjectGuid,
    loot_obj: ObjectGuid,
    loot_list_id: u8,
    dungeon_encounter_id: u32,
    entry: LootEntry,
    claim: Option<LootClaimLease>,
) -> wow_world_core::session::mailbox::MasterLootGiveResult {
    let (state, hub) = crate::session::split_loot_ref(session);
    state
        .request_represented_remote_master_loot_give_like_cpp(
            hub,
            target,
            owner_guid,
            loot_obj,
            loot_list_id,
            dungeon_encounter_id,
            entry,
            claim,
        )
        .await
}

pub(crate) fn record_go_chest_release_meta(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    source: GameObjectLootSource,
) {
    wow_world_loot_ops::record_represented_gameobject_chest_release_metadata_like_cpp(
        session,
        gameobject_guid,
        source,
    )
}

pub(crate) fn apply_go_loot_release(
    session: &mut WorldSession,
    guid: ObjectGuid,
    player_guid: ObjectGuid,
    selected_pool_looted: bool,
    whole_object_fully_looted: bool,
) {
    session
        .loot_release_cx_like_cpp()
        .apply_represented_gameobject_loot_release_like_cpp(
            guid,
            player_guid,
            selected_pool_looted,
            whole_object_fully_looted,
            None,
        )
}

pub(crate) fn retire_destroyed_item_loot(
    session: &mut WorldSession,
    item_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let (state, mut hub) = crate::session::split_loot_mut(session);
    state.retire_committed_destroyed_item_loot_like_cpp(&mut hub, item_guid, player_guid)
}

pub(crate) fn close_retired_loot_windows(session: &mut WorldSession, player_guid: ObjectGuid) {
    let (state, mut hub) = crate::session::split_loot_mut(session);
    state.close_retired_active_loot_windows_like_cpp(&mut hub, player_guid)
}

pub(crate) fn quest_slot_quest_id(session: &WorldSession, slot: u8) -> Option<u32> {
    let owner = session.core.quest_objective_access_like_cpp();
    wow_world_quest::get_quest_slot_quest_id_like_cpp(
        &owner,
        &session.quest_state,
        slot,
        cfg!(test),
    )
}

pub(crate) async fn try_cancel_speed_no_control_auras(
    session: &mut WorldSession,
    mut pkt: WorldPacket,
) -> bool {
    let request = match CancelModSpeedNoControlAuras::read(&mut pkt) {
        Ok(request) if pkt.is_empty() => request,
        _ => return false,
    };
    if crate::session::hub_ref(session).player_moved_unit_guid_like_cpp()
        != Some(request.target_guid)
    {
        return false;
    }
    remove_rep_mod_speed_no_control_auras(session);
    true
}

pub(crate) async fn gm_ticket_get_case_status(session: &mut WorldSession, pkt: WorldPacket) {
    let policy = s12::support_feature_policy_for_test_like_cpp(&session);
    let (lifecycle, hub) = crate::session::split_lifecycle_mut(session);
    SupportHandlerCxLikeCpp::new(lifecycle, hub, &policy)
        .handle_gm_ticket_get_case_status(pkt)
        .await;
}

pub(crate) async fn confirm_respec_wipe(session: &mut WorldSession, packet: WorldPacket) {
    let generators = s12::id_gens(&session);
    wow_world_application::handle_confirm_respec_wipe_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        false,
        packet,
    )
    .await;
}

pub(crate) async fn learn_talents(
    session: &mut WorldSession,
    talent_tabs: &wow_data::TalentTabStore,
    mut packet: WorldPacket,
) {
    let request = match LearnTalents::read(&mut packet) {
        Ok(request) => request,
        Err(error) => {
            warn!("Bad LearnTalents: {error}");
            return;
        }
    };
    for talent_id in request.talent_ids {
        if wow_world_spell::learn_represented_talent_like_cpp(
            session,
            talent_tabs,
            u32::from(talent_id),
            0,
        ) {
            if let Some(talent_data) =
                crate::session::hub_ref(session).resolved_update_talent_data_packet_like_cpp()
            {
                session.send_packet(&talent_data);
            }
        }
    }
}

pub(crate) fn quest_status_persistence(
    session: &WorldSession,
    status: &PlayerQuestStatus,
) -> wow_persistence::QuestStatusPersistenceLikeCpp {
    session
        .catalogs
        .represented_quest_status_persistence_like_cpp(status)
}
