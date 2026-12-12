// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use wow_constants::{EnchantmentSlot, InventoryResult};
use wow_core::ObjectGuid;
use wow_entities::ItemPosCount;
use wow_entities::PlayerQuestStatusRecord as PlayerQuestStatus;
use wow_world_application::InventorySwapTargetLikeCpp;
use wow_world_inventory::RepresentedAutoUnequipOffhandLikeCpp;
use wow_world_quest::{
    ItemTransferQuestPersistencePlanLikeCpp, LoadSeasonalQuestStatusOutcomeLikeCpp,
    QuestSourceItemBoundPersistencePlanLikeCpp, SeasonalQuestStatusDbRowLikeCpp,
};

pub(crate) fn publish_inv_pos_changes(
    session: &mut crate::session::WorldSession,
    positions: &[(u8, u8)],
) {
    wow_world_application::publish_inventory_position_changes_like_cpp(session, positions)
}

pub(crate) fn apply_inv_remove_effects(
    session: &mut crate::session::WorldSession,
    bag: u8,
    slot: u8,
    item_guid: ObjectGuid,
    cleared_mainhand_enchantments: &[EnchantmentSlot],
) -> bool {
    wow_world_application::apply_inventory_item_remove_side_effects_like_cpp(
        session,
        bag,
        slot,
        item_guid,
        cleared_mainhand_enchantments,
    )
}

pub(crate) fn apply_inv_store_effects(
    session: &mut crate::session::WorldSession,
    bag: u8,
    slot: u8,
    item_guid: ObjectGuid,
) -> bool {
    wow_world_application::apply_inventory_item_store_side_effects_like_cpp(
        session, bag, slot, item_guid,
    )
}

pub(crate) fn apply_inv_relocation(
    session: &mut crate::session::WorldSession,
    source_bag: u8,
    source_slot: u8,
    destination_bag: u8,
    destination_slot: u8,
    moved_count: u32,
) -> bool {
    wow_world_application::apply_committed_inventory_item_relocation_like_cpp(
        session,
        source_bag,
        source_slot,
        destination_bag,
        destination_slot,
        moved_count,
    )
}

pub(crate) fn apply_inv_swap(
    session: &mut crate::session::WorldSession,
    source_bag: u8,
    source_slot: u8,
    destination_bag: u8,
    destination_slot: u8,
) -> bool {
    wow_world_application::apply_committed_inventory_item_swap_like_cpp(
        session,
        source_bag,
        source_slot,
        destination_bag,
        destination_slot,
    )
}

pub(crate) fn validate_swap_bag0(
    session: &crate::session::WorldSession,
    source_slot: u8,
    destination_slot: u8,
    swap: bool,
    require_exact_destination: bool,
) -> Option<(InventoryResult, InventorySwapTargetLikeCpp)> {
    validate_inv_swap_target(
        session,
        wow_entities::INVENTORY_SLOT_BAG_0,
        source_slot,
        wow_entities::INVENTORY_SLOT_BAG_0,
        destination_slot,
        swap,
        require_exact_destination,
    )
}

pub(crate) fn validate_inv_swap_target(
    session: &crate::session::WorldSession,
    source_bag: u8,
    source_slot: u8,
    destination_bag: u8,
    destination_slot: u8,
    swap: bool,
    require_exact_destination: bool,
) -> Option<(InventoryResult, InventorySwapTargetLikeCpp)> {
    wow_world_application::validate_inventory_swap_target_like_cpp(
        session,
        source_bag,
        source_slot,
        destination_bag,
        destination_slot,
        swap,
        require_exact_destination,
    )
}

pub(crate) fn plan_bank_existing_item(
    session: &crate::session::WorldSession,
    source_bag: u8,
    source_slot: u8,
    destination_bag: u8,
    destination_slot: u8,
    swap: bool,
) -> Option<(InventoryResult, Vec<ItemPosCount>)> {
    wow_world_application::plan_bank_existing_inventory_item_at_like_cpp(
        session,
        source_bag,
        source_slot,
        destination_bag,
        destination_slot,
        swap,
    )
}

pub(crate) fn plan_store_existing_item(
    session: &crate::session::WorldSession,
    source_bag: u8,
    source_slot: u8,
    destination_bag: u8,
    destination_slot: u8,
    swap: bool,
) -> Option<(InventoryResult, Vec<ItemPosCount>, Option<u32>)> {
    wow_world_application::plan_store_existing_inventory_item_at_like_cpp(
        session,
        source_bag,
        source_slot,
        destination_bag,
        destination_slot,
        swap,
    )
}

pub(crate) fn plan_store_new_direct_item(
    session: &crate::session::WorldSession,
    entry_id: u32,
    count: u32,
    bag: u8,
    slot: u8,
) -> Option<(InventoryResult, Vec<ItemPosCount>, Option<u32>)> {
    wow_world_application::plan_store_new_direct_inventory_item_at(
        session, entry_id, count, bag, slot,
    )
}

pub(crate) async fn repair_item_durability(
    session: &mut crate::session::WorldSession,
    item_guid: ObjectGuid,
    take_cost: bool,
    discount: f32,
    repair_cost_rate: f32,
) -> bool {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_inventory::repair_inventory_item_durability_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        item_guid,
        take_cost,
        discount,
        repair_cost_rate,
    )
    .await
}

pub(crate) async fn repair_all_player_money(
    session: &mut crate::session::WorldSession,
    discount: f32,
    repair_cost_rate: f32,
) -> bool {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_inventory::repair_all_inventory_item_durability_with_player_money_and_generator_like_cpp(
        session,
        generators.item.as_ref(),
        discount,
        repair_cost_rate,
    )
    .await
}

pub(crate) async fn repair_all_guild_bank(
    session: &mut crate::session::WorldSession,
    discount: f32,
    repair_cost_rate: f32,
) -> bool {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_inventory::repair_all_inventory_item_durability_with_guild_bank_and_generator_like_cpp(
        session,
        generators.item.as_ref(),
        discount,
        repair_cost_rate,
    )
    .await
}

pub(crate) fn apply_durability_loss_all(
    session: &mut crate::session::WorldSession,
    percent: f64,
    inventory: bool,
) -> usize {
    wow_world_inventory::apply_represented_durability_loss_all_like_cpp(session, percent, inventory)
}

pub(crate) fn record_item_mods(
    session: &mut crate::session::WorldSession,
    item_guid: ObjectGuid,
    slot: u8,
    apply: bool,
) -> usize {
    wow_world_inventory::record_represented_item_mods_like_cpp(session, item_guid, slot, apply)
}

pub(crate) fn send_item_bonus_stat_update(session: &mut crate::session::WorldSession) -> bool {
    wow_world_inventory::send_represented_item_bonus_player_stat_update_like_cpp(session)
}

pub(crate) fn record_set_item(
    session: &mut crate::session::WorldSession,
    item_guid: ObjectGuid,
    apply: bool,
) -> bool {
    wow_world_inventory::record_represented_items_set_item_like_cpp(session, item_guid, apply)
}

pub(crate) fn record_direct_inv_set_remove(
    session: &mut crate::session::WorldSession,
    bag: u8,
    slot: u8,
    item_guid: ObjectGuid,
) -> bool {
    wow_world_inventory::record_direct_inventory_item_set_remove_like_cpp(
        session, bag, slot, item_guid,
    )
}

pub(crate) fn auto_unequip_offhand(
    session: &mut crate::session::WorldSession,
    force: bool,
) -> bool {
    wow_world_inventory::represented_auto_unequip_offhand_if_need_like_cpp(session, force)
}

pub(crate) fn auto_unequip_offhand_reqs(
    session: &crate::session::WorldSession,
) -> &[RepresentedAutoUnequipOffhandLikeCpp] {
    session
        .inventory
        .represented_auto_unequip_offhand_requests_like_cpp()
}

pub(crate) fn add_item_appearance(
    session: &mut crate::session::WorldSession,
    item_modified_appearance_id: u32,
) -> Option<wow_entities::PlayerValuesUpdate> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.add_item_appearance_like_cpp(&mut hub, item_modified_appearance_id)
}

pub(crate) fn add_temp_item_appearance(
    session: &mut crate::session::WorldSession,
    item_modified_appearance_id: u32,
    item_guid: ObjectGuid,
) -> Option<wow_entities::PlayerValuesUpdate> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.add_temporary_item_appearance_like_cpp(&mut hub, item_modified_appearance_id, item_guid)
}

pub(crate) fn item_mod_appearance_ref(
    session: &crate::session::WorldSession,
    id: u32,
) -> Option<(u32, u16)> {
    session.catalogs.item_modified_appearance_ref(id)
}

pub(crate) fn item_mod_appearance_for_item(
    session: &crate::session::WorldSession,
    item_id: u32,
    appearance_mod_id: u32,
) -> Option<u32> {
    session
        .catalogs
        .item_modified_appearance_for_item(item_id, appearance_mod_id)
}

pub(crate) fn add_account_heirloom(
    session: &mut crate::session::WorldSession,
    item_id: u32,
    flags: u32,
) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.add_account_heirloom_like_cpp(&mut hub, item_id, flags)
}

pub(crate) fn load_seasonal_quests(
    session: &mut crate::session::WorldSession,
    rows: impl IntoIterator<Item = SeasonalQuestStatusDbRowLikeCpp>,
    quest_store: Option<&wow_data::quest::QuestStore>,
    quest_v2_store: Option<&wow_data::progression_rewards::QuestV2Store>,
) -> LoadSeasonalQuestStatusOutcomeLikeCpp {
    wow_world_quest::load_seasonal_quest_status_like_cpp(session, rows, quest_store, quest_v2_store)
}

pub(crate) fn send_qg_query_quest(
    session: &mut crate::session::WorldSession,
    source_guid: ObjectGuid,
    quest_id: u32,
) -> bool {
    wow_world_quest::send_represented_quest_giver_query_quest_like_cpp(
        session,
        source_guid,
        quest_id,
    )
}

pub(crate) fn use_creature_qg(
    session: &mut crate::session::WorldSession,
    creature_guid: ObjectGuid,
    creature_entry: u32,
) -> bool {
    wow_world_quest::use_represented_creature_questgiver_like_cpp(
        session,
        creature_guid,
        creature_entry,
    )
}

pub(crate) fn use_go_qg(
    session: &mut crate::session::WorldSession,
    gameobject_guid: ObjectGuid,
    player_guid: ObjectGuid,
    gameobject_entry: u32,
    source: wow_entities::QuestgiverUseSource,
) -> bool {
    wow_world_quest::use_represented_gameobject_questgiver_like_cpp(
        session,
        gameobject_guid,
        player_guid,
        gameobject_entry,
        source,
    )
}

pub(crate) fn set_loaded_quest_bit(
    session: &mut crate::session::WorldSession,
    quest_bit: u32,
) -> bool {
    wow_world_quest::set_loaded_quest_completed_bit_like_cpp(session, quest_bit)
}

pub(crate) fn clear_loaded_quest_bit(
    session: &mut crate::session::WorldSession,
    quest_bit: u32,
) -> bool {
    wow_world_quest::clear_loaded_quest_completed_bit_like_cpp(session, quest_bit)
}

pub(crate) fn can_complete_repeatable_quest(
    session: &crate::session::WorldSession,
    quest: &wow_data::quest::QuestTemplate,
) -> bool {
    wow_world_quest::can_complete_repeatable_quest_represented_bounded_like_cpp(session, quest)
}

pub(crate) fn first_free_quest_slot(session: &crate::session::WorldSession) -> Option<u8> {
    wow_world_quest::first_free_quest_slot_like_cpp(session)
}

pub(crate) fn plan_bank_item_quest_persist(
    session: &crate::session::WorldSession,
    entry_id: u32,
    quest_log_item_id: u32,
    moving_to_bank: bool,
    post_move_non_bank_count: u32,
    added_count: u32,
) -> Vec<PlayerQuestStatus> {
    wow_world_quest::plan_bank_item_quest_persistence_like_cpp(
        session,
        entry_id,
        quest_log_item_id,
        moving_to_bank,
        post_move_non_bank_count,
        added_count,
    )
}

pub(crate) fn begin_item_transfer_quest_persist(
    session: &crate::session::WorldSession,
    removed_entries_in_order: &[u32],
    post_removal_non_bank_counts: &[(u32, u32)],
) -> ItemTransferQuestPersistencePlanLikeCpp {
    wow_world_quest::begin_item_transfer_quest_persistence_like_cpp(
        session,
        removed_entries_in_order,
        post_removal_non_bank_counts,
    )
}

pub(crate) fn plan_item_transfer_withdrawal_quest(
    session: &crate::session::WorldSession,
    plan: &mut ItemTransferQuestPersistencePlanLikeCpp,
    entry_id: u32,
    quest_log_item_id: u32,
    count: u32,
) -> bool {
    wow_world_quest::plan_item_transfer_withdrawal_quest_persistence_like_cpp(
        session,
        plan,
        entry_id,
        quest_log_item_id,
        count,
    )
}

pub(crate) fn plan_item_transfer_quest_persist(
    session: &crate::session::WorldSession,
    removed_entries_in_order: &[u32],
    post_removal_non_bank_counts: &[(u32, u32)],
    added_items_in_order: &[(u32, u32, u32)],
) -> Vec<PlayerQuestStatus> {
    wow_world_quest::plan_item_transfer_quest_persistence_like_cpp(
        session,
        removed_entries_in_order,
        post_removal_non_bank_counts,
        added_items_in_order,
    )
}

pub(crate) fn plan_quest_src_bound_persist(
    session: &crate::session::WorldSession,
    entry_id: u32,
    quest_log_item_id: u32,
    count: u32,
) -> Option<QuestSourceItemBoundPersistencePlanLikeCpp> {
    wow_world_quest::plan_quest_source_item_bound_objective_persistence_like_cpp(
        session,
        entry_id,
        quest_log_item_id,
        count,
    )
}

pub(crate) fn seed_seasonal_quest(
    session: &mut crate::session::WorldSession,
    event_id: u16,
    quest_id: u32,
    completed_time: u64,
) {
    let _ = session.mutate_player_quest_gameplay_like_cpp(|state| {
        state.seed_seasonal_quest_like_cpp(event_id, quest_id, completed_time);
    });
}

pub(crate) fn quest_statuses_for_save(session: &crate::session::WorldSession) -> Vec<(u32, u8)> {
    let Some(state) = session.player_quest_gameplay_snapshot_like_cpp() else {
        return Vec::new();
    };
    let mut quests = state
        .statuses_like_cpp()
        .iter()
        .filter_map(|(quest_id, status)| {
            let store = session.catalogs.quests.store.as_ref();
            if state.rewarded_quest_ids_like_cpp().contains(quest_id)
                && store
                    .and_then(|store| store.get(*quest_id))
                    .is_some_and(|quest| !quest.is_repeatable())
            {
                return None;
            }
            Some((*quest_id, status.status))
        })
        .collect::<Vec<_>>();
    quests.sort_by_key(|(quest_id, _)| *quest_id);
    quests
}
