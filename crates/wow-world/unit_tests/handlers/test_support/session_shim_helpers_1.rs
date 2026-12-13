// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_data::{
    ItemCurrencyCostStore, PlayerCreateInfoCastSpellStoreLikeCpp, SpellAreaLikeCpp,
    SpellThreatEntryLikeCpp,
};
use wow_entities::{INVENTORY_SLOT_BAG_END, PlayerCustomizationChoice};
use wow_persistence::QuestPoiPersistencePortLikeCpp;
use wow_social::group::{GroupInstanceResetMethodLikeCpp, GroupInstanceResetResultLikeCpp};
use wow_world_core::session::PlayerCurrencyDelta;
use wow_world_entities::RepresentedGameObjectUseState;

use crate::handlers::test_support::session_helpers::{
    plan_add_currency_vendor, player_currencies, resolved_inv_item_obj, resolved_inv_item_objs,
    resolved_inv_items, set_player_currencies,
};
use crate::session::{RepresentedVoidStorageItemLikeCpp, WorldSession};

pub(crate) fn apply_player_powers_to_canonical(
    session: &WorldSession,
    player: &mut wow_entities::Player,
) {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.apply_represented_player_powers_to_canonical_like_cpp(hub, player)
}

pub(crate) fn kick_packet_spoof_sessions(
    session: &WorldSession,
    affected_account_ids: &[u32],
) -> usize {
    session
        .core
        .kick_packet_spoof_affected_sessions_like_cpp(affected_account_ids)
}

pub(crate) fn set_player_create_cast_spell_store(
    session: &mut WorldSession,
    store: Arc<PlayerCreateInfoCastSpellStoreLikeCpp>,
) {
    session
        .catalogs
        .set_player_create_cast_spell_store_like_cpp(store)
}

pub(crate) fn set_time_sync_clock_delta(session: &mut WorldSession, clock_delta: i64) {
    session
        .core
        .set_time_sync_clock_delta_for_test_like_cpp(clock_delta)
}

pub(crate) fn with_owned_void_storage<R>(
    session: &WorldSession,
    f: impl FnMut(&[Option<RepresentedVoidStorageItemLikeCpp>], bool) -> R,
) -> Option<R> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.with_owned_void_storage_like_cpp(hub, f)
}

pub(crate) fn go_is_per_player_despawned(session: &mut WorldSession, guid: ObjectGuid) -> bool {
    session
        .world_entities
        .represented_gameobject_is_per_player_despawned_like_cpp(guid)
}

pub(crate) fn loaded_visible_items_for_create(
    session: &WorldSession,
) -> Option<[(i32, u16, u16); 19]> {
    let mut visible_items = [(0i32, 0u16, 0u16); 19];
    for (slot, item) in resolved_inv_items(session)? {
        if (slot as usize) < 19 {
            visible_items[slot as usize] = resolved_inv_item_obj(session, item.guid)
                .map(|item_object| {
                    let (s, h) = crate::session::split_inventory_ref(session);
                    s.loaded_inventory_item_visible_fields_like_cpp(h, &item_object)
                })
                .unwrap_or((item.entry_id as i32, 0u16, 0u16));
        }
    }
    Some(visible_items)
}

pub(crate) fn mp5_regen_interrupted(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_player_mp5_regen_interrupted_like_cpp()
}

pub(crate) fn apply_move_time_skipped(
    session: &mut WorldSession,
    mover_guid: ObjectGuid,
    time_skipped: u32,
) -> bool {
    crate::session::hub_mut(session).apply_move_time_skipped_like_cpp(mover_guid, time_skipped)
}

pub(crate) fn load_completed_achievement_rows(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = u32>,
) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_completed_achievement_rows_like_cpp(&mut hub, rows)
}

pub(crate) fn set_guild_id_invited(session: &mut WorldSession, guild_id: u64) -> bool {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| player.set_guild_id_invited_like_cpp(guild_id))
        .is_some();
    if !canonical && session.core.player_handle_like_cpp.is_none() {
        let (social, hub) = crate::session::split_social_mut(session);
        return wow_world_social::mutate_player_guild_state_for_test_like_cpp(
            &hub.shared(),
            social,
            |state| {
                state.invited_guild_id = (guild_id != 0).then_some(guild_id);
            },
        )
        .is_some();
    }
    canonical
}

pub(crate) fn spell_threat_entry(
    session: &WorldSession,
    spell_id: u32,
) -> Option<&SpellThreatEntryLikeCpp> {
    session.catalogs.spell_threat_entry_like_cpp(spell_id)
}

pub(crate) fn avg_equipped_ilvl_updates(session: &WorldSession) -> &[f32] {
    session
        .inventory
        .represented_avg_equipped_item_level_updates_like_cpp()
}

pub(crate) fn avg_equipped_ilvl(session: &WorldSession) -> Option<f32> {
    let inventory_access = session.core.owned_inventory_access_like_cpp();
    let valuation_access = session.core.inventory_valuation_access_like_cpp();
    let modifier_access = session.core.owned_item_modifiers_access_like_cpp();
    let catalogs = session.catalogs.inventory_valuation_catalog_view_like_cpp();
    session
        .inventory
        .represented_avg_equipped_item_level_with_access_like_cpp(
            &inventory_access,
            &valuation_access,
            &modifier_access,
            &catalogs,
            &session.fixtures.identity.player_level,
            1,    // MIN_ITEM_LEVEL_LIKE_CPP
            1300, // MAX_ITEM_LEVEL_LIKE_CPP
        )
}

pub(crate) fn apply_initial_equipped_item_auras(session: &mut WorldSession) -> Option<usize> {
    let mut equipped: Vec<_> = resolved_inv_item_objs(session)?
        .values()
        .filter(|item| item.container_guid().is_empty() && item.slot() < INVENTORY_SLOT_BAG_END)
        .map(|item| (item.slot(), item.object().guid()))
        .collect();
    equipped.sort_by_key(|(slot, guid)| (*slot, guid.counter()));
    Some(
        equipped
            .into_iter()
            .map(|(_slot, item_guid)| {
                session
                    .player_aura_application_cx_like_cpp()
                    .apply_initial_item_equip_auras_like_cpp(item_guid)
            })
            .sum(),
    )
}

pub(crate) fn inv_slot_count(session: &WorldSession) -> Option<u8> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_player_inventory_slot_count_like_cpp(hub)
}

pub(crate) fn send_update_world_state(
    session: &WorldSession,
    variable_id: u32,
    value: i32,
    hidden: bool,
) {
    session
        .core
        .send_update_world_state_like_cpp(variable_id, value, hidden)
}

pub(crate) fn go_activate_to_quest(
    session: &WorldSession,
    gameobject_entry: u32,
    state: &RepresentedGameObjectUseState,
) -> bool {
    let owner = session.core.quest_objective_access_like_cpp();
    let inventory_access = session.core.owned_inventory_access_like_cpp();
    let player = session.core.quest_eligibility_access_like_cpp(
        &session.fixtures.identity.player_race,
        &session.fixtures.identity.player_class,
        &session.fixtures.identity.player_level,
        &session
            .fixtures
            .progression
            .player_skill_test_fixture_like_cpp
            .player_skill_records_like_cpp,
        &session.fixtures.progression.reputation_state_like_cpp,
    );
    let conditions = session.player_condition_projection_cx_like_cpp();
    let eligibility = wow_world_quest::QuestEligibilityCx::new(
        player,
        &session.quest_state,
        &session.catalogs,
        &conditions,
        cfg!(test),
    );
    wow_world_quest::represented_gameobject_activate_to_quest_like_cpp(
        &owner,
        &session.catalogs,
        &session.quest_state,
        &session.inventory,
        &inventory_access,
        &eligibility,
        gameobject_entry,
        state,
        cfg!(test),
    )
}

pub(crate) fn set_item_currency_cost_store(
    session: &mut WorldSession,
    store: Arc<ItemCurrencyCostStore>,
) {
    session.catalogs.set_item_currency_cost_store(store)
}

pub(crate) fn add_currency_vendor(
    session: &mut WorldSession,
    currency_id: u32,
    amount: u32,
) -> Result<Option<PlayerCurrencyDelta>, ()> {
    let mut currencies = player_currencies(session).ok_or(())?;
    let delta = plan_add_currency_vendor(session, &mut currencies, currency_id, amount)?;
    if !set_player_currencies(session, currencies) {
        return Err(());
    }
    Ok(delta)
}

pub(crate) fn player_out_of_bounds(session: &WorldSession) -> bool {
    session.fixtures.movement.player_out_of_bounds_like_cpp()
}

pub(crate) fn set_can_swim_to_fly(session: &mut WorldSession, enable: bool) -> bool {
    crate::session::hub_mut(session).set_represented_can_swim_to_fly_transition_like_cpp(enable)
}

pub(crate) fn arena_team_id_invited(session: &WorldSession) -> u32 {
    let (state, hub) = crate::session::split_social_ref(session);
    state.represented_arena_team_id_invited_like_cpp(hub)
}

pub(crate) fn set_arena_team_id_invited(session: &mut WorldSession, arena_team_id: u32) -> bool {
    let (state, mut hub) = crate::session::split_social_mut(session);
    state.set_represented_arena_team_id_invited_like_cpp(&mut hub, arena_team_id)
}

pub(crate) fn apply_instance_reset_result(
    session: &mut WorldSession,
    map_id: u32,
    result: GroupInstanceResetResultLikeCpp,
    method: GroupInstanceResetMethodLikeCpp,
) -> bool {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.apply_represented_player_instance_reset_result_like_cpp(&mut hub, map_id, result, method)
}

pub(crate) fn quest_push_sender_mismatch_count(session: &WorldSession) -> u32 {
    session
        .quest_state
        .represented_quest_push_result_sender_mismatch_count_like_cpp()
}

pub(crate) fn set_quest_poi_port(
    session: &mut WorldSession,
    port: Arc<dyn QuestPoiPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_quest_poi_persistence_port_like_cpp(port);
}

pub(crate) fn owned_player_customizations(
    session: &WorldSession,
) -> Option<Vec<PlayerCustomizationChoice>> {
    crate::session::hub_ref(session).owned_player_customizations_like_cpp()
}

pub(crate) fn player_logout_flag(session: &WorldSession) -> bool {
    session.lifecycle.player_logout_like_cpp()
}

pub(crate) fn spell_area_for_aura_bounds(
    session: &WorldSession,
    spell_id: u32,
) -> Vec<&SpellAreaLikeCpp> {
    session
        .catalogs
        .spell_area_for_aura_map_bounds_like_cpp(spell_id)
}

pub(crate) fn has_aura_state(session: &WorldSession, aura_state: u32) -> bool {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.represented_has_aura_state_like_cpp(hub, aura_state)
}
