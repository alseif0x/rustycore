// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::HashMap;

use wow_core::{ObjectGuid, Position};
use wow_data::is_player_meeting_condition_like_cpp;
use wow_entities::{Item, PlayerCurrency, PlayerInventoryItem as InventoryItem};
use wow_packet::packets::misc::DungeonDifficultySet;

use crate::session::{PlayerCurrencyDelta, WorldSession};

pub(crate) fn set_player_currencies(
    session: &mut WorldSession,
    currencies: HashMap<u32, PlayerCurrency>,
) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_player_currencies_like_cpp(&mut hub, currencies)
}

pub(crate) fn player_currencies(session: &WorldSession) -> Option<HashMap<u32, PlayerCurrency>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.player_currencies_like_cpp(hub)
}

pub(crate) fn locked_to_encounter(
    session: &WorldSession,
    player_guid: ObjectGuid,
    dungeon_encounter_id: u32,
) -> Option<bool> {
    let (state, hub) = crate::session::split_instances_ref(session);
    state.player_is_locked_to_dungeon_encounter_like_cpp(hub, player_guid, dungeon_encounter_id)
}

pub(crate) fn replace_difficulty_prefs(
    session: &mut WorldSession,
    dungeon: u32,
    raid: u32,
    legacy_raid: u32,
) -> bool {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.replace_player_difficulty_preferences_like_cpp(&mut hub, dungeon, raid, legacy_raid)
}

pub(crate) fn dungeon_difficulty_pkt(session: &WorldSession) -> Option<DungeonDifficultySet> {
    let (state, hub) = crate::session::split_instances_ref(session);
    state.represented_dungeon_difficulty_packet_like_cpp(hub)
}

pub(crate) fn failed_map_diff_condition(
    session: &WorldSession,
    map_difficulty_id: u32,
) -> Option<u32> {
    let store = session
        .catalogs
        .maps
        .difficulty_x_condition_store
        .as_ref()?;
    let player_conditions = session.catalogs.player_condition_store.as_ref()?;
    let context = session.represented_player_condition_context_like_cpp()?;
    store.failed_condition_like_cpp(map_difficulty_id, player_conditions, |condition| {
        context
            .as_context(session)
            .is_some_and(|context| is_player_meeting_condition_like_cpp(condition, &context))
    })
}

pub(crate) fn set_zone_area_auth_complete(session: &mut WorldSession, complete: bool) {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.set_player_zone_area_authority_complete_like_cpp(&mut hub, complete)
}

pub(crate) fn set_pending_teleport(
    session: &mut WorldSession,
    destination: Option<(u32, Position)>,
) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.set_pending_teleport_like_cpp(&mut hub, destination)
}

pub(crate) fn load_char_reputation_rows(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = wow_progression::mgr::CharacterReputationRowLikeCpp>,
) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_character_reputation_rows_like_cpp(&mut hub, rows)
}

pub(crate) fn mark_talents_loaded(session: &mut WorldSession) {
    let _ = crate::session::hub_mut(session).mark_talents_loaded_like_cpp();
    wow_world_quest::refresh_represented_talent_points_like_cpp(session);
}

pub(crate) fn plan_add_currency_vendor(
    session: &WorldSession,
    currencies: &mut HashMap<u32, PlayerCurrency>,
    currency_id: u32,
    amount: u32,
) -> Result<Option<PlayerCurrencyDelta>, ()> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.plan_add_currency_vendor_like_cpp(hub, currencies, currency_id, amount)
}

pub(crate) fn resolved_pass_on_loot(session: &WorldSession) -> Option<bool> {
    let (state, hub) = crate::session::split_loot_ref(session);
    state.resolved_pass_on_group_loot_like_cpp(hub)
}

pub(crate) fn interaction_source_guid(session: &WorldSession) -> Option<ObjectGuid> {
    let (state, hub) = crate::session::split_interaction_ref(session);
    state.player_interaction_source_guid_like_cpp(hub)
}

pub(crate) fn set_player_gold(session: &mut WorldSession, gold: u64) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_player_gold_like_cpp(&mut hub, gold)
}

pub(crate) fn non_bank_item_count(session: &WorldSession, entry_id: u32) -> Option<u32> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_non_bank_item_count_like_cpp(hub, entry_id)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn load_equip_set_row(
    session: &mut WorldSession,
    guid: u64,
    set_id: u32,
    set_name: String,
    set_icon: String,
    ignore_mask: u32,
    assigned_spec_index: i32,
    pieces: [ObjectGuid; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.load_represented_equipment_set_row_like_cpp(
        &mut hub,
        guid,
        set_id,
        set_name,
        set_icon,
        ignore_mask,
        assigned_spec_index,
        pieces,
    )
}

pub(crate) fn apply_committed_new_inv_item(
    session: &mut WorldSession,
    bag: u8,
    slot: u8,
    inventory_item: InventoryItem,
    item_object: Item,
) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.apply_committed_new_inventory_item_at_like_cpp(
        &mut hub,
        bag,
        slot,
        inventory_item,
        item_object,
    )
}

pub(crate) fn reg_loaded_item_duration_refs(
    session: &mut WorldSession,
    loaded_item_guids: &[ObjectGuid],
    loaded_equipped_item_guids: &[ObjectGuid],
) -> (
    Vec<wow_entities::PlayerItemTimeUpdate>,
    Vec<wow_entities::PlayerEnchantTimeUpdate>,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.register_loaded_inventory_item_duration_refs_like_cpp(
        &mut hub,
        loaded_item_guids,
        loaded_equipped_item_guids,
    )
}

pub(crate) fn insert_inv_item_obj(session: &mut WorldSession, item: Item) -> Option<Item> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.insert_inventory_item_object(&mut hub, item)
}

pub(crate) fn insert_inv_item(
    session: &mut WorldSession,
    slot: u8,
    item: InventoryItem,
) -> Option<InventoryItem> {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.insert_inventory_item_like_cpp(&mut hub, slot, item)
}

pub(crate) fn inv_item_counts(session: &WorldSession) -> Option<HashMap<u32, u32>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_inventory_item_counts_like_cpp(hub)
}

pub(crate) fn resolved_inv_items(session: &WorldSession) -> Option<HashMap<u8, InventoryItem>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_inventory_items_like_cpp(hub)
}

pub(crate) fn resolved_inv_item(session: &WorldSession, slot: u8) -> Option<InventoryItem> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_inventory_item_like_cpp(hub, slot)
}

pub(crate) fn resolved_inv_item_obj(session: &WorldSession, guid: ObjectGuid) -> Option<Item> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_inventory_item_object_like_cpp(hub, guid)
}

pub(crate) fn get_inv_item_by_pos(
    session: &WorldSession,
    bag: u8,
    slot: u8,
) -> Option<InventoryItem> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.get_inventory_item_by_pos(hub, bag, slot)
}

pub(crate) fn mut_gameobject<R>(
    session: &mut WorldSession,
    guid: ObjectGuid,
    f: impl FnOnce(&mut wow_entities::GameObject) -> R,
) -> Option<R> {
    let (state, mut hub) = crate::session::split_world_entities_mut(session);
    state.mutate_canonical_gameobject_by_guid_like_cpp(&mut hub, guid, f)
}

pub(crate) fn unit_pkt_update_to_obj(
    session: &WorldSession,
    unit_guid: ObjectGuid,
    map_id: u16,
    packet_update: wow_packet::packets::update::UnitDataValuesDeltaUpdate,
) -> wow_packet::packets::update::UpdateObject {
    wow_world_quest::unit_update_publication::represented_unit_packet_update_to_update_object_like_cpp(
        session,
        unit_guid,
        map_id,
        packet_update,
    )
}

pub(crate) fn viewer_creature_npc_flags(
    session: &WorldSession,
    creature_guid: ObjectGuid,
    npc_flags: u64,
) -> u64 {
    wow_world_quest::unit_update_publication::represented_viewer_dependent_creature_npc_flags_like_cpp(
        session,
        creature_guid,
        npc_flags,
    )
}

pub(crate) fn set_transport_pos(session: &mut WorldSession, position: Option<Position>) {
    wow_world_character::set_player_transport_position_like_cpp(session, position)
}

pub(crate) fn player_is_alive(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).player_is_alive_like_cpp()
}

pub(crate) fn set_player_gm(session: &mut WorldSession, is_game_master: bool) {
    crate::session::hub_mut(session).set_player_game_master_like_cpp(is_game_master)
}

pub(crate) fn set_player_mounted(session: &mut WorldSession, mounted: bool) {
    crate::session::hub_mut(session).set_player_mounted_like_cpp(mounted)
}

pub(crate) fn player_mounted(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).player_mounted_like_cpp()
}

pub(crate) fn set_player_cheat_god(session: &mut WorldSession, enabled: bool) {
    crate::session::hub_mut(session).set_player_cheat_god_like_cpp(enabled)
}

pub(crate) fn player_res_snapshot(
    session: &WorldSession,
) -> Option<wow_entities::PlayerResurrectionStateLikeCpp> {
    wow_world_spell::player_resurrection_state_snapshot_like_cpp(session)
}

pub(crate) fn invalidate_quest_status_auth(session: &mut WorldSession) {
    wow_world_quest::QuestSessionHostLikeCpp::invalidate_player_quest_status_authority_like_cpp(
        session,
    )
}

pub(crate) fn active_trade_partner(session: &WorldSession) -> Option<Option<ObjectGuid>> {
    wow_world_social::resolved_represented_active_trade_partner_like_cpp(
        &session.core,
        &session.social,
    )
}

pub(crate) fn apply_login_passive_auras(session: &mut WorldSession) -> usize {
    wow_world_application::apply_login_passive_known_spell_auras_like_cpp(session)
}

pub(crate) fn apply_prev_rank_passive_auras(
    session: &mut WorldSession,
    known_spells: &[i32],
) -> usize {
    wow_world_application::apply_loaded_known_spell_previous_rank_passive_auras_like_cpp(
        session,
        known_spells,
    )
}

pub(crate) fn set_at_login_flags(session: &mut WorldSession, flags: u16) -> bool {
    wow_world_spell::set_represented_at_login_flags_like_cpp(session, flags)
}

pub(crate) fn resolved_at_login_flags(session: &WorldSession) -> Option<u16> {
    wow_world_spell::resolved_represented_at_login_flags_like_cpp(session)
}

pub(crate) fn player_has_flag(session: &WorldSession, flag: u32) -> bool {
    wow_world_entities::represented_player_has_flag_like_cpp(session, flag)
}

pub(crate) fn player_flags_value(session: &WorldSession) -> Option<u32> {
    wow_world_entities::represented_player_flags_value_like_cpp(session)
}

pub(crate) async fn apply_deferred_vis_refresh(
    session: &mut WorldSession,
    catalogs: &crate::session::CreatureSpawnCatalogsLikeCpp,
    intent: wow_map::PlayerVisibilityRefreshIntentLikeCpp,
) {
    wow_world_entities::apply_deferred_player_visibility_refresh_like_cpp(session, catalogs, intent)
        .await
}

pub(crate) fn taxi_edge_distance(
    session: &WorldSession,
    destination_has_required_team_flag: bool,
    destination_condition_id: u32,
    distance: u32,
) -> u32 {
    if !destination_has_required_team_flag {
        return u16::MAX as u32;
    }
    if !session.represented_meets_player_condition_id_like_cpp(destination_condition_id) {
        return u16::MAX as u32;
    }
    distance
}

pub(crate) fn set_loaded_player_name(session: &mut WorldSession, name: String) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.set_loaded_player_name_like_cpp(&mut hub, name)
}

pub(crate) fn set_loaded_identity(
    session: &mut WorldSession,
    map_id: u16,
    race: u8,
    class: u8,
    level: u8,
    gender: u8,
) {
    wow_world_application::set_loaded_player_identity_like_cpp(
        session, map_id, race, class, level, gender,
    )
}

pub(crate) fn load_xp_rest_bonus(session: &mut WorldSession, rest_state: u8, rest_bonus: f32) {
    wow_world_instances::load_represented_xp_rest_bonus_like_cpp(session, rest_state, rest_bonus)
}
