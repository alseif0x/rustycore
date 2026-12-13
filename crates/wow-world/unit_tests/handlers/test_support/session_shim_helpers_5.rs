// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use wow_constants::InventoryResult;
use wow_core::{EquipmentSetGuidGeneratorLikeCpp, ObjectGuid, ObjectGuidGenerator};
use wow_data::{
    AreaTriggerDb2Store, AreaTriggerScriptStoreLikeCpp, PetDefaultSpellsEntryLikeCpp,
    PetLevelupSpellSetLikeCpp, SpellGroupStackRuleLikeCpp, TavernAreaTriggerStoreLikeCpp,
};
use wow_entities::{
    AuraApplicationLikeCpp as AuraApplication, Item, ItemStorageTemplate, PetAuraLikeCpp,
    PlayerEquipmentSetLikeCpp as RepresentedEquipmentSetLikeCpp, PlayerEquipmentSetsLikeCpp,
    PlayerInventoryItem as InventoryItem, PlayerValuesUpdate, RepresentedAuraEffectLikeCpp,
    explored_zones_db_string_from_blocks_like_cpp,
};
use wow_packet::packets::misc::{AccountDataTimes, AccountHeirloom, AccountToy};
use wow_persistence::SessionAccountStatePortLikeCpp;
use wow_world_core::session::{
    RepresentedPlayerSkillLikeCpp, RepresentedWargameInviteAcceptanceLikeCpp,
};
use wow_world_instances::RepresentedAreaZoneCriteriaLikeCpp;
use wow_world_inventory::RepresentedItemModsReapplyEventLikeCpp;
use wow_world_spell::RepresentedPlayerSpellLikeCpp;

use crate::session::{
    AreaTriggerScriptDispatcherLikeCpp, ItemValuationCatalogsLikeCpp,
    RepresentedAtLoginFlagRemovalLikeCpp, RepresentedAuctionRemoveItemLikeCpp,
    RepresentedAuctionSellItemLikeCpp, RepresentedBattlegroundQueueTypeIdLikeCpp,
    RepresentedBattlemasterHelloLikeCpp, RepresentedBattlemasterJoinSkirmishLikeCpp,
    RepresentedItemLevelCapsLikeCpp, WorldSession,
};
use crate::spell_acquisition::SpellAcquisitionPostCommitActionLikeCpp;

const MIN_ITEM_LEVEL_LIKE_CPP: u32 = 1;
const MAX_ITEM_LEVEL_LIKE_CPP: u32 = 1300;

// spell_state/acquisition
pub(crate) fn rep_spell_acq_post_commit_actions(
    session: &WorldSession,
) -> &[SpellAcquisitionPostCommitActionLikeCpp] {
    session
        .spell_state
        .represented_spell_acquisition_post_commit_actions_like_cpp()
}

pub(crate) fn record_spell_acq_post_commit_action(
    session: &mut WorldSession,
    action: SpellAcquisitionPostCommitActionLikeCpp,
) {
    session
        .spell_state
        .record_spell_acquisition_post_commit_action_like_cpp(action)
}

pub(crate) fn replace_complete_spell_acq_runtime(
    session: &mut WorldSession,
    spell_rows: impl IntoIterator<Item = RepresentedPlayerSpellLikeCpp>,
    traits: impl IntoIterator<Item = (i32, i32)>,
    overrides: impl IntoIterator<Item = (i32, i32)>,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
    occupied_skill_slots: u16,
    non_durable_skill_tombstones: BTreeSet<u16>,
) -> bool {
    let owner = session.core.player_acquisition_owner_access_like_cpp();
    let result = wow_world_application::install_represented_spell_acquisition_runtime_like_cpp(
        &owner,
        &mut session.spell_state,
        spell_rows,
        traits,
        overrides,
        skill_records,
        occupied_skill_slots,
        non_durable_skill_tombstones,
        cfg!(test),
        (
            &mut session
                .fixtures
                .progression
                .player_skill_test_fixture_like_cpp,
            &mut session.fixtures.progression.represented_enchanting_skill,
        ),
    );
    if result.is_ok() {
        session.sync_player_registry_state_like_cpp();
        true
    } else {
        false
    }
}

// player_items/equipment_sets
pub(crate) fn insert_rep_equip_set(
    session: &mut WorldSession,
    guid: u64,
    equipment_set: RepresentedEquipmentSetLikeCpp,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.insert_represented_equipment_set_like_cpp(&mut hub, guid, equipment_set)
}

pub(crate) fn rep_equip_set(
    session: &WorldSession,
    guid: u64,
) -> Option<RepresentedEquipmentSetLikeCpp> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_equipment_set_like_cpp(hub, guid)
}

pub(crate) fn set_equip_set_guid_gen(
    session: &mut WorldSession,
    generator: Arc<EquipmentSetGuidGeneratorLikeCpp>,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_equipment_set_guid_generator_like_cpp(&mut hub, generator)
}

pub(crate) fn equip_set_guid_gen(
    session: &WorldSession,
) -> Option<Arc<EquipmentSetGuidGeneratorLikeCpp>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.equipment_set_guid_generator_for_test_like_cpp(hub)
}

pub(crate) fn mark_equip_sets_saved(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.mark_equipment_sets_saved_like_cpp(&mut hub)
}

pub(crate) fn with_owned_equip_sets<R>(
    session: &WorldSession,
    f: impl FnMut(&PlayerEquipmentSetsLikeCpp) -> R,
) -> Option<R> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.with_owned_equipment_sets_like_cpp(hub, f)
}

pub(crate) fn clear_rep_equip_sets(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.clear_represented_equipment_sets_like_cpp(&mut hub)
}

pub(crate) fn delete_rep_equip_set(session: &mut WorldSession, id: u64) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.delete_represented_equipment_set_like_cpp(&mut hub, id)
}

// battleground_adapter
pub(crate) fn set_player_bg_type_id(session: &mut WorldSession, bg_type_id: u32) -> bool {
    crate::session::hub_mut(session).set_player_battleground_type_id_like_cpp(bg_type_id)
}

pub(crate) fn set_player_bg_context(
    session: &mut WorldSession,
    bg_type_id: u32,
    bg_map_id: u32,
) -> bool {
    crate::session::hub_mut(session).set_player_battleground_context_like_cpp(bg_type_id, bg_map_id)
}

pub(crate) fn set_rep_bg_status(session: &mut WorldSession, status: Option<u8>) {
    crate::session::hub_mut(session).set_represented_battleground_status_like_cpp(status)
}

pub(crate) fn add_rep_bg_queue_slot(
    session: &mut WorldSession,
    slot: u32,
    queue_type_id: RepresentedBattlegroundQueueTypeIdLikeCpp,
    invited_instance_guid: u32,
) {
    crate::session::hub_mut(session).add_represented_battleground_queue_slot_like_cpp(
        slot,
        queue_type_id,
        invited_instance_guid,
    )
}

pub(crate) fn rep_battlemaster_hellos(
    session: &WorldSession,
) -> &[RepresentedBattlemasterHelloLikeCpp] {
    session
        .fixtures
        .battleground
        .represented_battlemaster_hellos_like_cpp()
}

pub(crate) fn rep_battlemaster_join_skirmishes(
    session: &WorldSession,
) -> &[RepresentedBattlemasterJoinSkirmishLikeCpp] {
    session
        .fixtures
        .battleground
        .represented_battlemaster_join_skirmishes_like_cpp()
}

pub(crate) fn rep_wargame_invite_acceptances(
    session: &WorldSession,
) -> &[RepresentedWargameInviteAcceptanceLikeCpp] {
    session
        .fixtures
        .battleground
        .represented_wargame_invite_acceptances_like_cpp()
}

pub(crate) fn rep_bg_status_is_wait_leave(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_battleground_status_is_wait_leave_like_cpp()
}

// world_state/operations
pub(crate) fn set_area_trigger_db2_store(
    session: &mut WorldSession,
    store: Arc<AreaTriggerDb2Store>,
) {
    session.catalogs.set_area_trigger_db2_store(store)
}

pub(crate) fn set_area_trigger_script_store(
    session: &mut WorldSession,
    store: Arc<AreaTriggerScriptStoreLikeCpp>,
) {
    session.catalogs.set_area_trigger_script_store(store)
}

pub(crate) fn set_area_trigger_script_dispatcher(
    session: &mut WorldSession,
    dispatcher: AreaTriggerScriptDispatcherLikeCpp,
) {
    crate::session::world_state::operations::set_area_trigger_script_dispatcher_for_test(
        session, dispatcher,
    )
}

pub(crate) fn set_tavern_area_trigger_store(
    session: &mut WorldSession,
    store: Arc<TavernAreaTriggerStoreLikeCpp>,
) {
    session.catalogs.set_tavern_area_trigger_store(store)
}

pub(crate) fn rep_area_zone_criteria(
    session: &WorldSession,
) -> &[RepresentedAreaZoneCriteriaLikeCpp] {
    session.instances.represented_area_zone_criteria_like_cpp()
}

pub(crate) fn rep_explored_zones_db_string(session: &WorldSession) -> Option<String> {
    Some(explored_zones_db_string_from_blocks_like_cpp(
        &wow_world_instances::player_explored_zones_snapshot_like_cpp(session)?,
    ))
}

pub(crate) fn update_area_rep(session: &mut WorldSession, new_area: u32) -> bool {
    wow_world_instances::update_area_represented_with_rest_update_like_cpp(session, new_area, true)
}

pub(crate) fn set_area_spirit_healer_guid(
    session: &mut WorldSession,
    healer_guid: ObjectGuid,
) -> bool {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.set_area_spirit_healer_guid_like_cpp(&mut hub, healer_guid)
}

pub(crate) fn area_spirit_healer_guid(session: &WorldSession) -> Option<ObjectGuid> {
    let canonical = session.core.with_owned_player_like_cpp(|player| {
        player.resurrection_state_like_cpp().area_spirit_healer_guid
    });
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return Some(session.fixtures.combat.area_spirit_healer_guid_like_cpp);
    }
    canonical
}

// lifecycle_ops/operations
pub(crate) fn acct_heirloom_rows(session: &WorldSession) -> Vec<(u32, u32)> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_heirloom_rows_like_cpp(hub)
}

pub(crate) fn acct_heirloom_bonus(session: &WorldSession, item_id: u32) -> u32 {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_heirloom_bonus_like_cpp(hub, item_id)
}

pub(crate) fn acct_heirloom_packet_rows(session: &WorldSession) -> Vec<AccountHeirloom> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_heirloom_packet_rows_like_cpp(hub)
}

pub(crate) fn acct_toy_rows(session: &WorldSession) -> Vec<(u32, bool, bool)> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_toy_rows_like_cpp(hub)
}

pub(crate) fn acct_toy_packet_rows(session: &WorldSession) -> Vec<AccountToy> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_toy_packet_rows_like_cpp(hub)
}

pub(crate) fn set_acct_data(
    session: &mut WorldSession,
    data_type: u8,
    time: i64,
    data: String,
) -> bool {
    session
        .lifecycle
        .set_account_data_like_cpp(data_type, time, data)
}

pub(crate) fn rep_at_login_flag_removals(
    session: &WorldSession,
) -> &[RepresentedAtLoginFlagRemovalLikeCpp] {
    session
        .lifecycle
        .represented_at_login_flag_removals_like_cpp()
}

pub(crate) fn check_acct_heirloom_upgrades(
    session: &mut WorldSession,
    item_id: u32,
) -> Option<PlayerValuesUpdate> {
    crate::session::cx_lifecycle(session).check_account_heirloom_upgrades_like_cpp(item_id)
}

pub(crate) fn acct_data_times(
    session: &WorldSession,
    player_guid: ObjectGuid,
    mask: u32,
) -> AccountDataTimes {
    session
        .lifecycle
        .account_data_times_like_cpp(player_guid, mask)
}

pub(crate) fn set_session_acct_state_port(
    session: &mut WorldSession,
    port: Arc<dyn SessionAccountStatePortLikeCpp>,
) {
    session
        .lifecycle
        .set_session_account_state_port_like_cpp(port)
}

// spell_state/aura_application
pub(crate) fn same_effect_stack_rule_aura_types(
    session: &WorldSession,
    group_id: u32,
) -> Option<&BTreeSet<i32>> {
    session
        .catalogs
        .same_effect_stack_rule_aura_types_like_cpp(group_id)
}

pub(crate) fn remove_player_visible_aura(
    session: &mut WorldSession,
    slot: u8,
) -> Option<AuraApplication> {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.remove_player_visible_aura_like_cpp(&mut hub, slot)
}

pub(crate) fn apply_session_aura(
    session: &mut WorldSession,
    spell_id: i32,
    caster_guid: ObjectGuid,
    duration_ms: u32,
    aura_flags: u32,
) -> Result<(), &'static str> {
    session
        .player_aura_application_cx_like_cpp()
        .apply_aura_with_effect_mask_like_cpp(
            spell_id,
            caster_guid,
            duration_ms,
            aura_flags,
            0x0000_0001,
        )
}

pub(crate) fn remove_rep_mod_speed_no_control_auras(session: &mut WorldSession) -> usize {
    let (spell_state, inventory, loot, quest_state, hub) =
        crate::session::split_aura_application_mut(session);
    wow_world_application::remove_represented_cancelable_auras_by_effect_like_cpp(
        hub,
        spell_state,
        inventory,
        loot,
        quest_state,
        cfg!(test),
        RepresentedAuraEffectLikeCpp::ModSpeedNoControl,
    )
}

// spell_pet_catalogs
pub(crate) fn spell_group_spell_map_bounds(session: &WorldSession, group_id: u32) -> &[i32] {
    session
        .catalogs
        .spell_group_spell_map_bounds_like_cpp(group_id)
}

pub(crate) fn is_spell_member_of_spell_group(
    session: &WorldSession,
    spell_id: u32,
    group_id: u32,
) -> bool {
    session
        .catalogs
        .is_spell_member_of_spell_group_like_cpp(spell_id, group_id)
}

pub(crate) fn set_of_spells_in_spell_group(session: &WorldSession, group_id: u32) -> BTreeSet<u32> {
    session
        .catalogs
        .set_of_spells_in_spell_group_like_cpp(group_id)
}

pub(crate) fn spell_group_stack_rule(
    session: &WorldSession,
    group_id: u32,
) -> SpellGroupStackRuleLikeCpp {
    session.catalogs.spell_group_stack_rule_like_cpp(group_id)
}

pub(crate) fn check_spell_group_stack_rules(
    session: &WorldSession,
    first_rank_spell_id_1: u32,
    first_rank_spell_id_2: u32,
) -> SpellGroupStackRuleLikeCpp {
    session
        .catalogs
        .check_spell_group_stack_rules_like_cpp(first_rank_spell_id_1, first_rank_spell_id_2)
}

pub(crate) fn session_pet_aura(
    session: &WorldSession,
    spell_id: u32,
    effect_index: u8,
) -> Option<&PetAuraLikeCpp> {
    session.catalogs.pet_aura_like_cpp(spell_id, effect_index)
}

pub(crate) fn pet_levelup_spell_list(
    session: &WorldSession,
    pet_family: u32,
) -> Option<&PetLevelupSpellSetLikeCpp> {
    session.catalogs.pet_levelup_spell_list_like_cpp(pet_family)
}

pub(crate) fn pet_default_spells_entry(
    session: &WorldSession,
    id: i32,
) -> Option<&PetDefaultSpellsEntryLikeCpp> {
    session.catalogs.pet_default_spells_entry_like_cpp(id)
}

pub(crate) fn pet_family_spells(session: &WorldSession, pet_family: u32) -> Option<Vec<u32>> {
    session.catalogs.pet_family_spells_like_cpp(pet_family)
}

pub(crate) fn model_for_totem(session: &WorldSession, spell_id: u32, race_id: u8) -> u32 {
    session.catalogs.model_for_totem_like_cpp(spell_id, race_id)
}

pub(crate) fn spell_spell_group_map_bounds(session: &WorldSession, spell_id: u32) -> &[u32] {
    session
        .catalogs
        .spell_spell_group_map_bounds_like_cpp(spell_id)
}

// player_items/items
pub(crate) fn set_item_guid_gen(session: &mut WorldSession, generator: Arc<ObjectGuidGenerator>) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_item_guid_generator_like_cpp(&mut hub, generator)
}

pub(crate) fn item_guid_gen_for_bridge(session: &WorldSession) -> Option<Arc<ObjectGuidGenerator>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.item_guid_generator_like_cpp_for_bridge(hub)
}

pub(crate) fn alloc_item_instance_guids(
    session: &WorldSession,
    count: usize,
) -> Option<Vec<(u64, ObjectGuid)>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.allocate_item_instance_guids_like_cpp(hub, count)
}

pub(crate) fn rep_auction_remove_items(
    session: &WorldSession,
) -> &[RepresentedAuctionRemoveItemLikeCpp] {
    session
        .inventory
        .represented_auction_remove_items_like_cpp()
}

pub(crate) fn rep_auction_sell_items(
    session: &WorldSession,
) -> &[RepresentedAuctionSellItemLikeCpp] {
    session.inventory.represented_auction_sell_items_like_cpp()
}

pub(crate) fn session_buyback_items(session: &WorldSession) -> &HashMap<u8, InventoryItem> {
    session.inventory.buyback_items_like_cpp()
}

pub(crate) fn rep_item_mod_reapply_events(
    session: &WorldSession,
) -> &[RepresentedItemModsReapplyEventLikeCpp] {
    session
        .inventory
        .represented_item_mod_reapply_events_like_cpp()
}

pub(crate) fn can_destroy_direct_item(
    session: &WorldSession,
    slot: u8,
    source_item: Option<&Item>,
    proto: Option<&ItemStorageTemplate>,
    source_is_not_empty_bag: bool,
) -> InventoryResult {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.can_destroy_direct_item_like_cpp(hub, slot, source_item, proto, source_is_not_empty_bag)
}

pub(crate) fn session_item_display_id(
    session: &WorldSession,
    item_id: u32,
    appearance_mod_id: u32,
) -> Option<u32> {
    session.catalogs.item_display_id(item_id, appearance_mod_id)
}

pub(crate) fn is_item_bound_account_wide(session: &WorldSession, item_id: u32) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.is_item_bound_account_wide(hub, item_id)
}

// player_items/valuation
pub(crate) fn item_valuation_catalogs(session: &WorldSession) -> ItemValuationCatalogsLikeCpp {
    session.catalogs.item_valuation_catalogs_for_test_like_cpp()
}

pub(crate) fn item_buy_price(
    session: &WorldSession,
    item_id: u32,
    quality: u32,
    item_level: u32,
) -> Option<(u32, bool)> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.item_buy_price_like_cpp(hub, item_id, quality, item_level)
}

pub(crate) fn item_sell_price(
    session: &WorldSession,
    item_id: u32,
    quality: u32,
    item_level: u32,
) -> Option<u32> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.item_sell_price_like_cpp(hub, item_id, quality, item_level)
}

pub(crate) fn rep_using_pvp_item_levels(session: &WorldSession) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_using_pvp_item_levels_like_cpp(hub)
}

pub(crate) fn set_rep_item_level_caps(
    session: &mut WorldSession,
    caps: RepresentedItemLevelCapsLikeCpp,
) -> bool {
    session
        .inventory
        .set_player_item_level_caps_with_access_like_cpp(
            &session.core.owned_item_modifiers_access_like_cpp(),
            caps,
            cfg!(test),
        )
}

pub(crate) fn set_rep_using_pvp_item_levels(session: &mut WorldSession, active: bool) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_represented_using_pvp_item_levels_like_cpp(&mut hub, active)
}

pub(crate) fn resolved_using_pvp_item_levels(session: &WorldSession) -> Option<bool> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_using_pvp_item_levels_like_cpp(hub)
}

pub(crate) fn update_rep_item_level_area_scaling(session: &mut WorldSession) -> bool {
    wow_world_inventory::update_represented_item_level_area_based_scaling_with_publication_like_cpp(
        session, true,
    )
    .unwrap_or(false)
}

pub(crate) fn rep_item_level(
    session: &WorldSession,
    entry_id: u32,
    runtime_item: Option<&Item>,
) -> Option<u32> {
    let valuation_access = session.core.inventory_valuation_access_like_cpp();
    let modifier_access = session.core.owned_item_modifiers_access_like_cpp();
    let catalogs = session.catalogs.inventory_valuation_catalog_view_like_cpp();
    session
        .inventory
        .represented_item_level_with_access_like_cpp(
            &valuation_access,
            &modifier_access,
            &catalogs,
            entry_id,
            runtime_item,
            MIN_ITEM_LEVEL_LIKE_CPP,
            MAX_ITEM_LEVEL_LIKE_CPP,
            &session.fixtures.identity.player_level,
        )
}

pub(crate) fn set_item_guid_gen_seed(session: &mut WorldSession, next_id: i64) {
    set_item_guid_gen(
        session,
        Arc::new(ObjectGuidGenerator::new(
            wow_core::guid::HighGuid::Item,
            next_id,
        )),
    )
}
