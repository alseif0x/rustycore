// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use wow_constants::ItemContext;
use wow_core::ObjectGuid;
use wow_data::battle_pet_selection::{
    BattlePetSelectionStoreLikeCpp, BattlePetTrainerSelectionLikeCpp,
};
use wow_data::quest::QuestTemplate;
use wow_data::{
    BattlePetBreedStateStore, BattlePetSpeciesStateStore, BattlePetSpeciesStore,
    BattlePetXpGameTableLikeCpp, ItemModifiedAppearanceEntry, TransmogSetItemEntry,
};
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END, Item, ItemLimitCategoryTemplate,
    PlayerFavoriteAppearanceStateLikeCpp as FavoriteAppearanceStateLikeCpp,
    PlayerInventoryItem as InventoryItem, PlayerInventoryRuntime,
    PlayerItemModifierRuntimeStateLikeCpp, PlayerValuesUpdate,
};
use wow_world_core::session::battle_pet_adapter::{
    RepresentedBattlePetCageItemLikeCpp, RepresentedBattlePetQueryCompanionLikeCpp,
    RepresentedBattlePetSaveInfoLikeCpp,
};
use wow_world_core::session::player_class_mask_for_transmog_like_cpp;
use wow_world_inventory::{
    RepresentedItemBonusActionLikeCpp, RepresentedItemSetAuraRefreshEventLikeCpp,
    RepresentedItemSetSpellEventLikeCpp,
};

use crate::handlers::test_support::battle_pet_helpers::bp_remove_pet;
use crate::handlers::test_support::session_helpers::resolved_inv_item_obj;
use crate::session::{
    AccountItemAppearanceSavePlanLikeCpp, AccountTransmogIllusionSavePlanLikeCpp,
    RepresentedItemBonusStateLikeCpp, RepresentedItemSetEffectLikeCpp, WorldSession,
};

// pets/battle_pet
pub(crate) fn bpet_selection_store(
    session: &WorldSession,
) -> Option<&Arc<BattlePetSelectionStoreLikeCpp>> {
    session.fixtures.pets.battle_pet_selection_store_like_cpp()
}

pub(crate) fn set_bpet_purchase_selection_override(
    session: &mut WorldSession,
    selection: Option<BattlePetTrainerSelectionLikeCpp>,
) {
    session
        .fixtures
        .pets
        .set_battle_pet_purchase_selection_override_like_cpp(selection)
}

pub(crate) fn set_bpet_breed_state_store(
    session: &mut WorldSession,
    store: Arc<BattlePetBreedStateStore>,
) {
    session
        .fixtures
        .pets
        .set_battle_pet_breed_state_store(store)
}

pub(crate) fn set_bpet_species_store(
    session: &mut WorldSession,
    store: Arc<BattlePetSpeciesStore>,
) {
    session.fixtures.pets.set_battle_pet_species_store(store)
}

pub(crate) fn set_bpet_species_state_store(
    session: &mut WorldSession,
    store: Arc<BattlePetSpeciesStateStore>,
) {
    session
        .fixtures
        .pets
        .set_battle_pet_species_state_store(store)
}

pub(crate) fn set_bpet_xp_game_table(
    session: &mut WorldSession,
    table: Arc<BattlePetXpGameTableLikeCpp>,
) {
    session.fixtures.pets.set_battle_pet_xp_game_table(table)
}

pub(crate) fn add_rep_bpet(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    flags: u16,
    save_info: RepresentedBattlePetSaveInfoLikeCpp,
) {
    session
        .fixtures
        .pets
        .add_represented_battle_pet_like_cpp(pet_guid, flags, save_info)
}

pub(crate) fn bpet_clear_fanfare(session: &mut WorldSession, pet_guid: ObjectGuid) -> bool {
    session
        .fixtures
        .pets
        .battle_pet_clear_fanfare_like_cpp(pet_guid)
}

pub(crate) fn bpet_set_flags(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    flags: u16,
    control_type: u8,
) -> bool {
    session
        .fixtures
        .pets
        .battle_pet_set_flags_like_cpp(pet_guid, flags, control_type)
}

pub(crate) fn bpet_heal_pct(session: &mut WorldSession, pct: u8) -> usize {
    crate::session::hub_mut(session).battle_pet_heal_battle_pets_pct_like_cpp(pct)
}

pub(crate) fn rep_bpet_unique_owned_criteria(session: &WorldSession) -> u32 {
    session
        .fixtures
        .pets
        .represented_battle_pet_unique_owned_criteria_like_cpp()
}

pub(crate) fn rep_bpet_learned_new_criteria(session: &WorldSession) -> &[u32] {
    session
        .fixtures
        .pets
        .represented_battle_pet_learned_new_pet_criteria_like_cpp()
}

pub(crate) fn rep_bpet_cage_items(
    session: &WorldSession,
) -> &[RepresentedBattlePetCageItemLikeCpp] {
    session
        .fixtures
        .pets
        .represented_battle_pet_cage_items_like_cpp()
}

pub(crate) fn set_rep_bpet_query_companion(
    session: &mut WorldSession,
    unit_guid: ObjectGuid,
    companion: RepresentedBattlePetQueryCompanionLikeCpp,
) {
    session
        .fixtures
        .pets
        .set_represented_battle_pet_query_companion_like_cpp(unit_guid, companion)
}

pub(crate) fn bpet_summon_toggle(session: &mut WorldSession, pet_guid: ObjectGuid) -> bool {
    let (lifecycle, hub) = crate::session::split_battle_pet_handler_mut(session);
    wow_world_inventory::BattlePetHandlerCxLikeCpp::new(hub, lifecycle, cfg!(test))
        .battle_pet_summon_toggle_like_cpp(pet_guid)
}

pub(crate) fn rep_bpet_query_companion(
    session: &WorldSession,
    unit_guid: ObjectGuid,
) -> Option<RepresentedBattlePetQueryCompanionLikeCpp> {
    crate::session::hub_ref(session).represented_battle_pet_query_companion_like_cpp(unit_guid)
}

pub(crate) async fn bpet_remove_pet_durable(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
) -> bool {
    let Some(attachment) = session.lifecycle.battle_pet_account_attachment_like_cpp() else {
        return bp_remove_pet(session, pet_guid);
    };
    let owner = Arc::clone(attachment.owner_like_cpp());
    let lease = attachment.lease_id_like_cpp();
    match owner.try_remove_pet_like_cpp(lease, pet_guid).await {
        Ok(()) => true,
        Err(error) => {
            crate::session::hub_ref(session)
                .log_battle_pet_mutation_failure_like_cpp("remove", pet_guid, &error);
            false
        }
    }
}

// player_items/appearance
pub(crate) fn transmog_set_items(
    session: &WorldSession,
    transmog_set_id: u32,
) -> Option<&[TransmogSetItemEntry]> {
    session
        .catalogs
        .transmog_set_items_like_cpp(transmog_set_id)
}

pub(crate) fn transmog_set_item_mod_apps(
    session: &WorldSession,
    transmog_set_id: u32,
) -> Vec<&ItemModifiedAppearanceEntry> {
    session
        .catalogs
        .transmog_set_item_modified_appearances_like_cpp(transmog_set_id)
}

pub(crate) fn rep_has_item_appearance(
    session: &WorldSession,
    item_modified_appearance_id: u32,
) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_has_item_appearance_like_cpp(hub, item_modified_appearance_id)
}

pub(crate) fn has_transmog_illusion(session: &WorldSession, transmog_illusion_id: u32) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.has_transmog_illusion_like_cpp(hub, transmog_illusion_id)
}

pub(crate) fn rep_fav_item_appearance_state(
    session: &WorldSession,
    item_modified_appearance_id: u32,
) -> Option<FavoriteAppearanceStateLikeCpp> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_favorite_item_appearance_state_like_cpp(hub, item_modified_appearance_id)
}

pub(crate) fn is_transmog_set_completed(session: &WorldSession, transmog_set_id: u32) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.is_transmog_set_completed_like_cpp(hub, transmog_set_id)
}

pub(crate) fn acct_item_appearance_save_plan(
    session: &mut WorldSession,
) -> Option<AccountItemAppearanceSavePlanLikeCpp> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.account_item_appearance_save_plan_like_cpp(&mut hub)
}

pub(crate) fn acct_transmog_illusion_save_plan(
    session: &WorldSession,
) -> Option<AccountTransmogIllusionSavePlanLikeCpp> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.account_transmog_illusion_save_plan_like_cpp(hub)
}

pub(crate) fn acct_transmog_active_player_rows(session: &WorldSession) -> Vec<u32> {
    crate::session::hub_ref(session).account_transmog_active_player_rows_like_cpp()
}

pub(crate) fn replay_rewarded_quest_direct_item_apps(
    session: &mut WorldSession,
    quest: &QuestTemplate,
) -> Option<PlayerValuesUpdate> {
    let reward_item_ids = quest
        .reward_choice_items
        .iter()
        .map(|(item_id, _quantity)| *item_id)
        .chain(quest.reward_items.iter().copied())
        .filter(|item_id| *item_id != 0)
        .collect::<Vec<_>>();

    let mut last_update = None;
    for item_id in reward_item_ids {
        if let Some(update) =
            wow_world_inventory::add_item_appearance_for_item_like_cpp(session, item_id, 0)
        {
            last_update = Some(update);
        }
    }

    last_update
}

pub(crate) fn replay_rewarded_quest_item_apps(
    session: &mut WorldSession,
    quest: &QuestTemplate,
) -> Option<PlayerValuesUpdate> {
    let mut last_update = replay_rewarded_quest_direct_item_apps(session, quest);
    let player_class_mask = player_class_mask_for_transmog_like_cpp(
        crate::session::hub_ref(session).player_class_like_cpp(),
    );
    let package_item_ids = session
        .catalogs
        .quests
        .package_item_store
        .as_ref()
        .map(|store| {
            store
                .quest_package_items_like_cpp(quest.quest_package_id)
                .filter_map(|item| u32::try_from(item.item_id).ok())
                .filter(|item_id| *item_id != 0)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    for item_id in package_item_ids {
        let Some(item_spec_class_mask) = session
            .catalogs
            .item_spec_class_mask_from_overrides_like_cpp(item_id)
        else {
            continue;
        };
        if (item_spec_class_mask & player_class_mask) == 0 {
            continue;
        }

        if let Some(update) =
            wow_world_inventory::add_item_appearance_for_item_like_cpp(session, item_id, 0)
        {
            last_update = Some(update);
        }
    }

    last_update
}

pub(crate) fn set_appearance_is_fav(
    session: &mut WorldSession,
    item_modified_appearance_id: u32,
    apply: bool,
) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_appearance_is_favorite_like_cpp(&mut hub, item_modified_appearance_id, apply)
}

pub(crate) fn remove_temp_item_appearance(
    session: &mut WorldSession,
    item_modified_appearance_id: u32,
    item_guid: ObjectGuid,
) -> Option<PlayerValuesUpdate> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.remove_temporary_item_appearance_like_cpp(
        &mut hub,
        item_modified_appearance_id,
        item_guid,
    )
}

pub(crate) fn items_providing_temp_appearance(
    session: &WorldSession,
    item_modified_appearance_id: u32,
) -> HashSet<ObjectGuid> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.items_providing_temporary_appearance_like_cpp(hub, item_modified_appearance_id)
}

pub(crate) fn has_item_appearance(
    session: &WorldSession,
    item_modified_appearance_id: u32,
) -> (bool, bool) {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.has_item_appearance_like_cpp(hub, item_modified_appearance_id)
}

// player_items/modifiers
pub(crate) fn rep_item_bonus_actions(
    session: &WorldSession,
) -> &[RepresentedItemBonusActionLikeCpp] {
    session.inventory.represented_item_bonus_actions_like_cpp()
}

pub(crate) fn rep_item_set_spell_events(
    session: &WorldSession,
) -> &[RepresentedItemSetSpellEventLikeCpp] {
    session
        .inventory
        .represented_item_set_spell_events_like_cpp()
}

pub(crate) fn rep_item_set_aura_refresh_events(
    session: &WorldSession,
) -> &[RepresentedItemSetAuraRefreshEventLikeCpp] {
    session
        .inventory
        .represented_item_set_aura_refresh_events_like_cpp()
}

pub(crate) fn rep_item_set_effect(
    session: &WorldSession,
    item_set_id: u32,
) -> Option<RepresentedItemSetEffectLikeCpp> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_item_set_effect_like_cpp(hub, item_set_id)
}

pub(crate) fn rep_item_bonus_state(session: &WorldSession) -> RepresentedItemBonusStateLikeCpp {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_item_bonus_state_like_cpp(hub)
}

pub(crate) fn item_limit_category_template(
    session: &WorldSession,
    limit_category_id: u32,
) -> Option<ItemLimitCategoryTemplate> {
    session
        .player_condition_projection_cx_like_cpp()
        .item_limit_category_template_like_cpp(limit_category_id)
}

pub(crate) fn player_item_mod_runtime_snapshot(
    session: &WorldSession,
) -> Option<PlayerItemModifierRuntimeStateLikeCpp> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.player_item_modifier_runtime_snapshot_like_cpp(hub)
}

pub(crate) fn add_player_item_set_item(
    session: &mut WorldSession,
    item_set_id: u32,
    item_guid: ObjectGuid,
) -> Option<usize> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.add_player_item_set_item_like_cpp(&mut hub, item_set_id, item_guid)
}

pub(crate) fn add_player_item_set_bonus(
    session: &mut WorldSession,
    item_set_id: u32,
    spell_entry_id: u32,
) -> Option<bool> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.add_player_item_set_bonus_like_cpp(&mut hub, item_set_id, spell_entry_id)
}

pub(crate) fn record_rep_update_item_set_auras(
    session: &mut WorldSession,
    form_change: bool,
) -> usize {
    let events = wow_world_application::plan_item_set_aura_refresh_with_access_like_cpp(
        &session.inventory,
        &session.core.owned_item_modifiers_access_like_cpp(),
        &crate::session::hub_ref(session).owned_item_set_access_like_cpp(),
        session.catalogs.spell_catalogs.spell_store.as_deref(),
        session
            .catalogs
            .spell_catalogs
            .spell_shapeshift_form_store
            .as_deref(),
        form_change,
        cfg!(test),
        &session.fixtures.auras.represented_shapeshift_form_like_cpp,
    );
    session
        .inventory
        .record_represented_item_set_aura_refresh_events_for_test_like_cpp(&events);
    events.len()
}

pub(crate) fn apply_rep_item_set_aura_refresh_events(
    session: &mut WorldSession,
    form_change: bool,
) -> usize {
    session
        .player_aura_application_cx_like_cpp()
        .apply_item_set_aura_refresh_events_like_cpp(form_change)
}

// player_items/storage
pub(crate) fn session_inv_items(session: &WorldSession) -> &HashMap<u8, InventoryItem> {
    session.inventory.inventory_items_like_cpp()
}

pub(crate) fn session_inv_item_objs(session: &WorldSession) -> &HashMap<ObjectGuid, Item> {
    session.inventory.inventory_item_objects_like_cpp()
}

pub(crate) fn update_inv_item_obj(
    session: &mut WorldSession,
    item_guid: ObjectGuid,
    update: impl FnOnce(&mut Item),
) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.update_inventory_item_object_like_cpp(&mut hub, item_guid, update)
}

pub(crate) fn mutate_player_inv_runtime<R>(
    session: &mut WorldSession,
    update: impl FnOnce(&mut PlayerInventoryRuntime) -> R,
) -> Option<R> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.mutate_player_inventory_runtime_like_cpp(&mut hub, update)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_inv_item_obj(
    session: &WorldSession,
    item_guid: ObjectGuid,
    entry_id: u32,
    owner_guid: ObjectGuid,
    count: u32,
    durability: u32,
    context: ItemContext,
    slot: u8,
) -> Item {
    crate::session::cx_inventory_ref(session).make_inventory_item_object(
        item_guid, entry_id, owner_guid, count, durability, context, slot,
    )
}

pub(crate) fn insert_new_inv_item(
    session: &mut WorldSession,
    item_guid: ObjectGuid,
    entry_id: u32,
    owner_guid: ObjectGuid,
    count: u32,
    slot: u8,
) {
    let item = make_inv_item_obj(
        session,
        item_guid,
        entry_id,
        owner_guid,
        count,
        0,
        ItemContext::None,
        slot,
    );
    crate::handlers::test_support::session_helpers::insert_inv_item_obj(session, item);
}

pub(crate) fn clear_all_inv_runtime(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.clear_all_inventory_runtime_like_cpp(&mut hub)
}

pub(crate) fn move_rep_direct_inv_item_with_mods(
    session: &mut WorldSession,
    src: u8,
    dst: u8,
) -> Option<bool> {
    let inventory_access = session.core.owned_inventory_access_like_cpp();
    let modifier_access = session.core.owned_item_modifiers_access_like_cpp();
    let item_sets = session.core.owned_item_set_access_like_cpp(
        session.catalogs.items.set_store.as_deref(),
        session
            .catalogs
            .spell_catalogs
            .item_set_spell_store
            .as_deref(),
        session.catalogs.spell_catalogs.spell_store.as_deref(),
        session.catalogs.heirloom_store.as_deref(),
        session.catalogs.items.stats_store.as_deref(),
        session.catalogs.curve_store.as_deref(),
        session.catalogs.curve_point_store.as_deref(),
        session.catalogs.content_tuning_store.as_deref(),
        &session
            .fixtures
            .progression
            .player_skill_test_fixture_like_cpp
            .player_skill_records_like_cpp,
        &session.fixtures.identity.player_level,
        &session
            .fixtures
            .progression
            .represented_primary_specialization_id_like_cpp,
    );

    session
        .inventory
        .move_direct_inventory_item_with_item_mods_for_equipment_set_like_cpp(
            &inventory_access,
            &modifier_access,
            &item_sets,
            session.catalogs.items.store.as_ref(),
            session.catalogs.items.stats_store.as_ref(),
            session.catalogs.scaling_stat_distribution_store.as_ref(),
            session.catalogs.scaling_stat_values_store.as_ref(),
            session.catalogs.shield_block_regular_game_table.as_ref(),
            session
                .catalogs
                .spell_catalogs
                .spell_shapeshift_form_store(),
            src,
            dst,
            &session.fixtures.identity.player_level,
            &session.fixtures.auras.represented_shapeshift_form_like_cpp,
            cfg!(test),
        )
}

pub(crate) fn record_destroyed_inv_item_mod_remove(
    session: &mut WorldSession,
    bag: u8,
    slot: u8,
    item_guid: ObjectGuid,
) -> bool {
    if bag != INVENTORY_SLOT_BAG_0 || slot >= INVENTORY_SLOT_BAG_END {
        return false;
    }
    if resolved_inv_item_obj(session, item_guid).is_some_and(|item| item.is_broken()) {
        return false;
    }

    wow_world_inventory::record_represented_item_mods_like_cpp(session, item_guid, slot, false) != 0
}
