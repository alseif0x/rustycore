// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::BTreeSet;

use crate::finalization::{FinalizationMode, FinalizationOutcome, FinalizationStep};
use crate::handlers::quest::PlayerQuestStatus;
use crate::session::{InventoryItem, WorldSession};
use wow_constants::{BuyResult, EnchantmentSlot, InventoryResult};
use wow_core::{ObjectGuid, Position};
use wow_entities::SwapItemPreflightPlan;
use wow_packet::WorldPacket;
use wow_packet::packets::item::{
    AutoEquipItem, AutoEquipItemSlot, AutoStoreBagItem, SwapInvItem, SwapItem,
};
use wow_packet::packets::misc::{
    AccountMount, AutoBankItem, AutoStoreBankItem, LogoutRequest, SpellChargeEntry,
    SpellHistoryEntry,
};
use wow_packet::packets::update::PlayerCombatStats;
use wow_world_application::{CommittedRepresentedTalentResetLikeCpp, SessionAccountSaveCxLikeCpp};
use wow_world_character::character_login_support::CharacterLoginLocationLikeCpp;
use wow_world_inventory::{DestroyQuestItemLikeCpp, InventoryEquipChildPlanLikeCpp};
use wow_world_lifecycle::RepresentedTalentResetStatePlanLikeCpp;
use wow_world_lifecycle::login_transport::PersistedTransportLoginLikeCpp;
use wow_world_loot_ops::wait_for_active_loot_persistence_with_generator_like_cpp;

pub(crate) fn skill_non_durable_tombstones(session: &WorldSession) -> BTreeSet<u16> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.player_skill_non_durable_tombstones_like_cpp(hub)
}

pub(crate) async fn exec_finalization_step(
    session: &mut WorldSession,
    step: FinalizationStep,
    mode: FinalizationMode,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) -> FinalizationOutcome {
    wow_world_application::execute_finalization_step(session, step, mode, item_guid_generator).await
}

pub(crate) async fn process_periodic_save(session: &mut WorldSession) {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_application::process_pending_periodic_player_save_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
    )
    .await
}

pub(crate) async fn process_periodic_save_with_gen(
    session: &mut WorldSession,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) {
    wow_world_application::process_pending_periodic_player_save_with_generator_like_cpp(
        session,
        item_guid_generator,
    )
    .await
}

pub(crate) async fn commit_talent_reset_at(
    session: &mut WorldSession,
    now_secs: u64,
    no_reset_talent_cost: bool,
) -> Option<CommittedRepresentedTalentResetLikeCpp> {
    wow_world_application::commit_represented_talent_reset_at_like_cpp(
        session,
        now_secs,
        no_reset_talent_cost,
    )
    .await
}

pub(crate) async fn confirm_respec_wipe_with_gen(
    session: &mut WorldSession,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    no_reset_talent_cost: bool,
    packet: WorldPacket,
) {
    wow_world_application::handle_confirm_respec_wipe_with_generator_like_cpp(
        session,
        item_guid_generator,
        no_reset_talent_cost,
        packet,
    )
    .await
}

pub(crate) async fn mark_char_offline(session: &mut WorldSession) -> FinalizationOutcome {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.mark_character_offline(&mut hub).await
}

pub(crate) async fn mark_char_acct_offline(session: &mut WorldSession) -> FinalizationOutcome {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state
        .mark_character_account_offline_like_cpp(&mut hub)
        .await
}

pub(crate) async fn mark_login_acct_offline(session: &mut WorldSession) -> FinalizationOutcome {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state
        .mark_login_account_offline_on_disconnect_like_cpp(&mut hub)
        .await
}

pub(crate) async fn save_acct_mounts(session: &mut WorldSession) -> FinalizationOutcome {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.save_account_mounts_like_cpp(&mut hub).await
}

pub(crate) async fn save_acct_toys(session: &mut WorldSession) -> FinalizationOutcome {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.save_account_toys_like_cpp(&mut hub).await
}

pub(crate) async fn save_acct_heirlooms(session: &mut WorldSession) -> FinalizationOutcome {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.save_account_heirlooms_like_cpp(&mut hub).await
}

pub(crate) async fn clear_buyback_on_logout(session: &mut WorldSession) -> FinalizationOutcome {
    let mut cx = crate::session::cx_lifecycle(session);
    SessionAccountSaveCxLikeCpp {
        lifecycle: &mut *cx.lifecycle,
        inventory: &mut *cx.inventory,
        hub: cx.hub.reborrow_like_cpp(),
    }
    .clear_buyback_on_logout()
    .await
}

pub(crate) async fn save_acct_appearances(session: &mut WorldSession) -> FinalizationOutcome {
    let mut cx = crate::session::cx_lifecycle(session);
    SessionAccountSaveCxLikeCpp {
        lifecycle: &mut *cx.lifecycle,
        inventory: &mut *cx.inventory,
        hub: cx.hub.reborrow_like_cpp(),
    }
    .save_account_item_appearances_like_cpp()
    .await
}

pub(crate) async fn save_acct_illusions(session: &mut WorldSession) -> FinalizationOutcome {
    let mut cx = crate::session::cx_lifecycle(session);
    SessionAccountSaveCxLikeCpp {
        lifecycle: &mut *cx.lifecycle,
        inventory: &mut *cx.inventory,
        hub: cx.hub.reborrow_like_cpp(),
    }
    .save_account_transmog_illusions_like_cpp()
    .await
}

pub(crate) async fn cleanup_shared_on_disconnect_with_gen(
    session: &mut WorldSession,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) -> FinalizationOutcome {
    wait_for_active_loot_persistence_with_generator_like_cpp(session, item_guid_generator).await;
    if let Some(player_guid) = session.player_guid()
        && session.loot.has_active_loot_views_like_cpp()
    {
        session.do_loot_release_all_like_cpp(player_guid).await;
    }
    session.cleanup_shared_runtime_state()
}

pub(crate) async fn cleanup_shared_on_disconnect(session: &mut WorldSession) {
    let generators = session.id_generators_for_test_like_cpp();
    cleanup_shared_on_disconnect_with_gen(session, generators.item.as_ref()).await;
}

pub(crate) fn unregister_player_reg(session: &WorldSession) {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.unregister_from_player_registry(hub)
}

pub(crate) fn set_player_logout(session: &mut WorldSession, player_logout: bool) {
    session.lifecycle.set_player_logout_like_cpp(player_logout);
    wow_world_entities::sync_current_player_session_visibility_detection_like_cpp(session);
}

pub(crate) fn restore_realm_chans(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.restore_realm_channels(&mut hub)
}

pub(crate) fn send_buy_err(
    session: &WorldSession,
    result: BuyResult,
    creature_guid: Option<ObjectGuid>,
    item: u32,
) {
    session.core.send_buy_error(result, creature_guid, item)
}

pub(crate) fn talent_reset_persist_plan(
    session: &WorldSession,
    guid_counter: u64,
    old_money: u64,
    new_money: u64,
    cost: u32,
    reset_time_secs: u64,
) -> Option<(
    RepresentedTalentResetStatePlanLikeCpp,
    wow_persistence::PlayerTalentResetPersistenceRequestLikeCpp,
)> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.represented_talent_reset_persistence_plan_like_cpp(
        hub,
        guid_counter,
        old_money,
        new_money,
        cost,
        reset_time_secs,
    )
}

pub(crate) async fn swap_inv_slots(
    session: &mut WorldSession,
    items: Vec<(u8, u8)>,
    src_slot: u8,
    dst_slot: u8,
) {
    swap_inv_item(
        session,
        SwapInvItem {
            inv_update: wow_packet::packets::item::InvUpdate { items },
            src_slot,
            dst_slot,
        },
    )
    .await;
}

pub(crate) async fn equip_slot_from(
    session: &mut WorldSession,
    items: Vec<(u8, u8)>,
    item: ObjectGuid,
    item_dst_slot: u8,
) {
    auto_equip_item_slot(
        session,
        AutoEquipItemSlot {
            inv_update: wow_packet::packets::item::InvUpdate { items },
            item,
            item_dst_slot,
        },
    )
    .await;
}

pub(crate) async fn swap_inv_item(session: &mut WorldSession, swap: SwapInvItem) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_swap_inv_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        swap,
    )
    .await;
}

pub(crate) async fn auto_equip_item(session: &mut WorldSession, equip: AutoEquipItem) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_auto_equip_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        equip,
    )
    .await;
}

pub(crate) async fn auto_equip_item_slot(session: &mut WorldSession, equip: AutoEquipItemSlot) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_auto_equip_item_slot_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        equip,
    )
    .await;
}

pub(crate) async fn swap_item(session: &mut WorldSession, swap: SwapItem) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_swap_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        swap,
    )
    .await;
}

pub(crate) async fn auto_store_bag_item(session: &mut WorldSession, store: AutoStoreBagItem) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_auto_store_bag_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        store,
    )
    .await;
}

pub(crate) async fn autobank_item(session: &mut WorldSession, packet: AutoBankItem) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_autobank_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        packet,
    )
    .await;
}

pub(crate) async fn autostore_bank_item(session: &mut WorldSession, packet: AutoStoreBankItem) {
    let generators = session.id_generators_for_test_like_cpp();
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_inventory::handle_autostore_bank_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &catalogs,
        packet,
    )
    .await;
}

pub(crate) fn plan_destroyed_inv_quest_persist(
    session: &WorldSession,
    destroyed_items: &[DestroyQuestItemLikeCpp],
) -> Option<Vec<PlayerQuestStatus>> {
    wow_world_inventory::plan_destroyed_inventory_quest_persistence_like_cpp(
        session,
        destroyed_items,
    )
}

pub(crate) fn plan_inv_child_redirect(
    session: &mut WorldSession,
    child_bag: u8,
    child_slot: u8,
    first_src: u16,
    first_dst: u16,
    second_src: u16,
    second_dst: u16,
) -> Result<u8, InventoryResult> {
    wow_world_inventory::plan_inventory_child_redirect_like_cpp(
        session, child_bag, child_slot, first_src, first_dst, second_src, second_dst,
    )
}

pub(crate) fn plan_inv_equip_child(
    session: &WorldSession,
    parent_bag: u8,
    parent_slot: u8,
    parent_guid: ObjectGuid,
) -> Result<Option<InventoryEquipChildPlanLikeCpp>, InventoryResult> {
    wow_world_inventory::plan_inventory_equip_child_like_cpp(
        session,
        parent_bag,
        parent_slot,
        parent_guid,
    )
}

pub(crate) fn direct_item_has_items(session: &WorldSession, item_guid: ObjectGuid) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.direct_item_contains_items(hub, item_guid)
}

pub(crate) fn plan_inv_swap_preflight(
    session: &WorldSession,
    src: u16,
    dst: u16,
) -> Option<SwapItemPreflightPlan> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.plan_inventory_swap_preflight_like_cpp(hub, src, dst)
}

pub(crate) fn inv_descendants_postorder(
    session: &WorldSession,
    container_guid: ObjectGuid,
) -> Option<Vec<(u8, u8, InventoryItem)>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_inventory_descendants_postorder_like_cpp(hub, container_guid)
}

pub(crate) fn send_item_reloc_update(
    session: &WorldSession,
    item_guid: ObjectGuid,
    dynamic_flags2_changed: bool,
    cleared_enchantments: &[EnchantmentSlot],
) {
    session
        .inventory
        .send_item_relocation_values_update_with_access_like_cpp(
            &session.core.owned_inventory_access_like_cpp(),
            &session.core.packet_publication_access_like_cpp(),
            item_guid,
            dynamic_flags2_changed,
            cleared_enchantments,
        )
}

pub(crate) fn send_item_dyn_flags_update(session: &WorldSession, item_guid: ObjectGuid) {
    session
        .inventory
        .send_item_dynamic_flags_values_update_with_access_like_cpp(
            &session.core.owned_inventory_access_like_cpp(),
            &session.core.packet_publication_access_like_cpp(),
            item_guid,
        )
}

pub(crate) fn can_use_current_bank(session: &WorldSession) -> bool {
    wow_world_inventory::can_use_current_bank_with_access_like_cpp(
        &session.interaction,
        &crate::session::hub_ref(session).trainer_npc_interaction_access_like_cpp(),
        &session.core.owned_inventory_access_like_cpp(),
    )
}

pub(crate) async fn logout_request(session: &mut WorldSession, req: LogoutRequest) {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawns = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_character::handle_logout_request_with_catalogs(
        session,
        wow_world_entities::ResurrectionOperationCatalogs {
            item_guid_generator: generators.item.as_ref(),
            creature_spawns: &creature_spawns,
            graveyards: None,
        },
        req,
    )
    .await
}

pub(crate) async fn send_init_pkts_after_add(
    session: &mut WorldSession,
    guid: ObjectGuid,
    position: &Position,
    map_id: i32,
    updateobject_trace_enabled: bool,
) -> bool {
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_character::send_initial_packets_after_add_to_map_with_catalogs_like_cpp(
        session,
        &catalogs,
        guid,
        position,
        map_id,
        updateobject_trace_enabled,
    )
    .await
}

pub(crate) fn continue_login_after_grid(
    session: &mut WorldSession,
    guid: ObjectGuid,
    map_id: i32,
    instance_id: u32,
    outcome: Option<crate::session::PlayerGridLoadOutcomeLikeCpp>,
) -> bool {
    wow_world_character::continue_login_after_grid_load_like_cpp(
        session,
        guid,
        map_id,
        instance_id,
        outcome,
    )
}

pub(crate) fn login_combat_stats(
    session: &mut WorldSession,
    race: u8,
    class: u8,
    level: u8,
    saved_health: Option<u32>,
    saved_power0: i32,
) -> Option<(PlayerCombatStats, i32, i32)> {
    wow_world_character::player_login_combat_stats_like_cpp(
        session,
        race,
        class,
        level,
        saved_health,
        saved_power0,
    )
}

pub(crate) async fn resolve_transport_login(
    session: &WorldSession,
    guid_low: u64,
    saved_map_id: u16,
    offset: Position,
) -> Option<PersistedTransportLoginLikeCpp> {
    wow_world_character::resolve_persisted_transport_login_like_cpp(
        session,
        guid_low,
        saved_map_id,
        offset,
    )
    .await
}

pub(crate) fn retry_login_homebind(
    session: &mut WorldSession,
    map_id: &mut i32,
    zone_id: &mut i32,
    position: &mut Position,
    homebind: CharacterLoginLocationLikeCpp,
) -> bool {
    wow_world_character::retry_login_at_homebind_like_cpp(
        session, map_id, zone_id, position, homebind,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn send_init_pkts_before_add(
    session: &mut WorldSession,
    guid: ObjectGuid,
    position: &Position,
    map_id: i32,
    zone_id: i32,
    homebind: CharacterLoginLocationLikeCpp,
    known_spells: Vec<i32>,
    favorite_spells: Vec<i32>,
    spell_history_entries: Vec<SpellHistoryEntry>,
    spell_charge_entries: Vec<SpellChargeEntry>,
    action_buttons: [i64; 180],
    account_mounts: Vec<AccountMount>,
    updateobject_trace_enabled: bool,
) -> bool {
    wow_world_character::send_initial_packets_before_add_to_map(
        session,
        guid,
        position,
        map_id,
        zone_id,
        homebind,
        known_spells,
        favorite_spells,
        spell_history_entries,
        spell_charge_entries,
        action_buttons,
        account_mounts,
        updateobject_trace_enabled,
    )
    .await
}

pub(crate) fn send_acct_heirlooms(session: &WorldSession) {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.send_account_heirlooms_like_cpp(hub)
}

pub(crate) fn load_cuf_profile(
    session: &mut WorldSession,
    id: u8,
    profile: wow_packet::packets::misc::CufProfile,
) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_represented_cuf_profile_like_cpp(&mut hub, id, profile)
}

pub(crate) fn load_cuf_profiles_pkt(
    session: &WorldSession,
) -> Option<wow_packet::packets::misc::LoadCufProfiles> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.represented_load_cuf_profiles_packet_like_cpp(hub)
}

pub(crate) fn set_loaded_customizations(
    session: &mut WorldSession,
    customizations: Vec<wow_packet::packets::update::ChrCustomizationChoiceValuesUpdate>,
) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.set_loaded_player_customizations_like_cpp(&mut hub, customizations)
}

pub(crate) fn send_fav_appearances(session: &WorldSession) {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.send_favorite_appearances_like_cpp(hub)
}

pub(crate) fn mark_equip_sets_loaded(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.mark_represented_equipment_sets_loaded_like_cpp(&mut hub)
}

pub(crate) fn load_equip_set_pkt(
    session: &WorldSession,
) -> Option<wow_packet::packets::misc::LoadEquipmentSet> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_load_equipment_set_packet_like_cpp(hub)
}

pub(crate) fn insert_buyback_item(
    session: &mut WorldSession,
    slot: u8,
    item: InventoryItem,
) -> Option<InventoryItem> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.insert_buyback_item_like_cpp(&mut hub, slot, item)
}

pub(crate) fn complete_equip_inv_load(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.complete_player_equipment_inventory_authority_load_like_cpp(&mut hub)
}
