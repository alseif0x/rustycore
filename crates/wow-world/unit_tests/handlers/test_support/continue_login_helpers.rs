// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_shim_helpers_4::creature_spawn_catalogs;
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use std::collections::{HashMap, HashSet};

use wow_core::ObjectGuid;
use wow_entities::MAX_POWERS_PER_CLASS;
use wow_packet::packets::misc::AccountMount;
use wow_world_core::session::{PlayerBootstrapCatalogsLikeCpp, RepresentedPlayerSkillLikeCpp};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_inventory::LoadedEquippedItemEnchantmentsOutcomeLikeCpp;

use crate::session::WorldSession;

pub(crate) fn set_known_spells(session: &mut WorldSession, spells: Vec<i32>) {
    wow_world_spell::set_known_spells_like_cpp(session, spells)
}

pub(crate) fn set_favorite_known_spells(session: &mut WorldSession, favorite_spells: HashSet<i32>) {
    wow_world_spell::set_represented_favorite_known_spells_like_cpp(session, favorite_spells)
}

pub(crate) fn apply_loaded_spell_deps(
    session: &mut WorldSession,
    known_spells: &mut Vec<i32>,
) -> usize {
    wow_world_spell::apply_loaded_known_spell_dependencies_like_cpp(session, known_spells)
}

pub(crate) fn apply_start_all_spells_with_catalogs(
    session: &mut WorldSession,
    player_bootstrap: &PlayerBootstrapCatalogsLikeCpp,
    known_spells: &mut Vec<i32>,
) -> usize {
    wow_world_spell::apply_represented_start_all_spells_with_catalogs_like_cpp(
        session,
        player_bootstrap,
        known_spells,
    )
}

pub(crate) fn apply_loaded_spell_dep_skills(
    session: &mut WorldSession,
    known_spells: &mut Vec<i32>,
    loaded_spell_side_effect_spells: &mut Vec<i32>,
) -> (usize, bool) {
    wow_world_spell::apply_loaded_spell_dependency_skills_like_cpp(
        session,
        known_spells,
        loaded_spell_side_effect_spells,
    )
}

pub(crate) fn apply_loaded_spell_deps_from_roots(
    session: &mut WorldSession,
    roots: &[i32],
    known_spells: &mut Vec<i32>,
) -> usize {
    wow_world_spell::apply_loaded_spell_dependencies_from_roots_like_cpp(
        session,
        roots,
        known_spells,
    )
}

pub(crate) async fn apply_first_login_cast_spells_with_catalogs(
    session: &mut WorldSession,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    player_bootstrap: &PlayerBootstrapCatalogsLikeCpp,
) -> usize {
    wow_world_spell::apply_represented_first_login_cast_spells_with_catalogs_like_cpp(
        session,
        item_guid_generator,
        creature_spawn_catalogs,
        player_bootstrap,
    )
    .await
}

pub(crate) fn promote_loaded_mount_spells(session: &mut WorldSession, spells: &[i32]) -> usize {
    wow_world_spell::promote_loaded_character_mount_spells_like_cpp(session, spells)
}

pub(crate) fn set_account_mounts(session: &mut WorldSession, mounts: Vec<AccountMount>) {
    wow_world_spell::set_account_mounts_like_cpp(session, mounts)
}

pub(crate) fn load_explored_zones(session: &mut WorldSession, input: &str) -> usize {
    wow_world_instances::load_represented_explored_zones_like_cpp(session, input)
}

pub(crate) fn load_character_titles(
    session: &mut WorldSession,
    known_titles: &str,
    chosen_title: u32,
) {
    wow_world_application::load_represented_character_titles_like_cpp(
        session,
        known_titles,
        chosen_title,
    )
}

pub(crate) fn login_known_spells_after_collections(session: &WorldSession) -> Vec<i32> {
    wow_world_application::login_known_spells_after_account_collections_like_cpp(session)
}

pub(crate) async fn load_account_toys(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_account_toys_like_cpp(&mut hub).await
}

pub(crate) async fn load_account_heirlooms(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.load_account_heirlooms_like_cpp(&mut hub).await
}

pub(crate) fn ensure_world_map(session: &mut WorldSession) -> Option<wow_map::CreateMapDecision> {
    wow_world_instances::ensure_canonical_world_map_for_current_player_like_cpp(session)
}

pub(crate) fn clamp_loaded_xp(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.clamp_loaded_player_xp_to_next_level_like_cpp(&mut hub)
}

pub(crate) async fn load_player_account_data(session: &mut WorldSession, guid: ObjectGuid) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state
        .load_player_account_data_like_cpp(&mut hub, guid)
        .await
}

pub(crate) fn set_loaded_player_flags(session: &mut WorldSession, player_flags: u32) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.set_loaded_player_flags_like_cpp(&mut hub, player_flags)
}

pub(crate) fn set_loaded_player_flags_ex(session: &mut WorldSession, player_flags_ex: u32) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.set_loaded_player_flags_ex_like_cpp(&mut hub, player_flags_ex)
}

pub(crate) fn set_loaded_player_powers(
    session: &mut WorldSession,
    powers: [i32; MAX_POWERS_PER_CLASS],
) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.set_loaded_player_powers_like_cpp(&mut hub, powers)
}

pub(crate) async fn load_completed_achievements(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    let _ = state.load_completed_achievements_like_cpp(&mut hub).await;
}

pub(crate) fn load_account_item_appearances(
    session: &mut WorldSession,
    known_appearance_blocks: impl IntoIterator<Item = (u32, u32)>,
    favorite_appearances: impl IntoIterator<Item = u32>,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.load_represented_account_item_appearances_like_cpp(
        &mut hub,
        known_appearance_blocks,
        favorite_appearances,
    )
}

pub(crate) fn load_account_transmog_illusions(
    session: &mut WorldSession,
    known_illusion_blocks: impl IntoIterator<Item = (u32, u32)>,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.load_represented_account_transmog_illusions_like_cpp(&mut hub, known_illusion_blocks)
}

pub(crate) fn set_bank_bag_slots(session: &mut WorldSession, count: u8) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_player_bank_bag_slot_count_like_cpp(&mut hub, count)
}

pub(crate) fn send_loaded_enchant_updates(
    session: &WorldSession,
    outcome: &LoadedEquippedItemEnchantmentsOutcomeLikeCpp,
) {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.send_loaded_equipped_item_enchantment_updates_like_cpp(hub, outcome)
}

pub(crate) fn set_inventory_slot_count(session: &mut WorldSession, count: u8) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_player_inventory_slot_count_like_cpp(&mut hub, count)
}

pub(crate) fn replace_skill_records(
    session: &mut WorldSession,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
    loaded: bool,
    complete: bool,
) -> bool {
    crate::session::hub_mut(session).replace_player_skill_records_like_cpp(
        skill_records,
        loaded,
        complete,
    )
}

pub(crate) fn tombstone_spell_hit_aura(session: &mut WorldSession) {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.tombstone_player_spell_hit_aura_authority_like_cpp(&mut hub)
}

pub(crate) async fn apply_first_login_cast_spells(session: &mut WorldSession) -> usize {
    let generators = s12::id_gens(&session);
    let creature_spawn_catalogs = creature_spawn_catalogs(&session);
    let player_bootstrap = s12::player_bootstrap_catalogs_for_test_like_cpp(&session);
    apply_first_login_cast_spells_with_catalogs(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        &player_bootstrap,
    )
    .await
}
