// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scoped free helpers retired from 18 100%-`#[cfg(test)]` `WorldSession` files (Wave A).

use crate::handlers::test_support::session_shim_helpers_12 as s12;
use crate::handlers::test_support::session_shim_helpers_13 as s13;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use wow_core::ObjectGuid;
use wow_entities::TitanGripPenaltyAction;
use wow_packet::packets::misc::TRADE_SLOT_COUNT_LIKE_CPP;

use crate::finalization::FinalizationMode;
use crate::session::{
    MoveSplineDoneTaxiEventLikeCpp, RepresentedAuctionPlaceBidLikeCpp,
    RepresentedCanDuelSpellCastLikeCpp, RepresentedForceDeselectLikeCpp,
    RepresentedPlayerSkillLikeCpp, RepresentedTalentRespecVisualSpellCastLikeCpp,
    VendorBuyItemTestOverrideLikeCpp, WorldSession,
};
use wow_world_core::session::SessionDriverPhaseLikeCpp;

// progression/skills_f3_shims
#[allow(dead_code)]
pub(crate) fn set_player_skill_values_like_cpp(
    session: &mut WorldSession,
    skill_values: HashMap<u16, u16>,
) -> bool {
    crate::session::hub_mut(session).set_player_skill_values_like_cpp(skill_values)
}

pub(crate) fn set_player_skill_records_like_cpp(
    session: &mut WorldSession,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
) -> bool {
    crate::session::hub_mut(session).set_player_skill_records_like_cpp(skill_records)
}

pub(crate) fn fixture_replace_player_skill_records_like_cpp(
    session: &mut WorldSession,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
    loaded: bool,
    complete: bool,
) -> bool {
    crate::session::hub_mut(session).fixture_replace_player_skill_records_like_cpp(
        skill_records,
        loaded,
        complete,
    )
}

pub(crate) fn replace_player_skill_runtime_exact_like_cpp(
    session: &mut WorldSession,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
    loaded: bool,
    complete: bool,
    occupied_slots: Option<u16>,
    tombstones: BTreeSet<u16>,
) -> bool {
    crate::session::hub_mut(session).replace_player_skill_runtime_exact_like_cpp(
        skill_records,
        loaded,
        complete,
        occupied_slots,
        tombstones,
    )
}

pub(crate) fn set_player_skill_occupied_slots_like_cpp(
    session: &mut WorldSession,
    occupied_slots: u16,
) -> bool {
    crate::session::hub_mut(session).set_player_skill_occupied_slots_like_cpp(occupied_slots)
}

pub(crate) fn fixture_set_player_skill_occupied_slots_like_cpp(
    session: &mut WorldSession,
    occupied_slots: u16,
) -> bool {
    crate::session::hub_mut(session)
        .fixture_set_player_skill_occupied_slots_like_cpp(occupied_slots)
}

pub(crate) fn player_skill_max_value_like_cpp(session: &WorldSession, skill_id: u16) -> u16 {
    crate::session::hub_ref(session).player_skill_max_value_like_cpp(skill_id)
}

pub(crate) fn player_skill_records_like_cpp(
    session: &WorldSession,
) -> HashMap<u16, RepresentedPlayerSkillLikeCpp> {
    crate::session::hub_ref(session).player_skill_records_like_cpp()
}

pub(crate) fn player_skill_value_like_cpp(session: &WorldSession, skill_id: u16) -> u16 {
    crate::session::hub_ref(session).player_skill_value_like_cpp(skill_id)
}

pub(crate) fn set_complete_player_skill_records_like_cpp(
    session: &mut WorldSession,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
    occupied_slots: u16,
) -> bool {
    crate::session::hub_mut(session)
        .set_complete_player_skill_records_like_cpp(skill_records, occupied_slots)
}

// quest/reset
pub(crate) fn seasonal_quest_bucket_like_cpp(
    session: &WorldSession,
    event_id: u16,
) -> Option<BTreeMap<u32, u64>> {
    crate::handlers::test_support::sf::quest_gameplay_snap(session)?
        .seasonal_quests_like_cpp()
        .get(&event_id)
        .cloned()
}

pub(crate) fn set_seasonal_quest_changed_like_cpp_for_test(
    session: &mut WorldSession,
    changed: bool,
) {
    let _ = crate::handlers::test_support::sf::mutate_quest_gameplay(session, |state| {
        state.set_seasonal_quest_changed_like_cpp(changed);
    });
}

pub(crate) fn seasonal_quest_changed_like_cpp(session: &WorldSession) -> bool {
    crate::handlers::test_support::sf::quest_gameplay_snap(session)
        .expect("test Player quest owner resolves")
        .seasonal_quest_changed_like_cpp()
}

// character_customization
pub(crate) fn delayed_operations_processed_like_cpp(session: &WorldSession) -> u32 {
    session
        .fixtures
        .movement
        .delayed_operations_processed_like_cpp
}

pub(crate) fn represented_chosen_title_like_cpp(session: &WorldSession) -> i32 {
    let canonical = session
        .core
        .with_owned_player_like_cpp(|player| player.data().player_title);
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return session
            .quest_state
            .fixture_represented_chosen_title_like_cpp();
    }
    canonical.expect("test Player title owner must resolve")
}

// driver/phases
pub(crate) fn driver_phase_trace_like_cpp(session: &WorldSession) -> &[SessionDriverPhaseLikeCpp] {
    &session.core.driver_phase_trace_like_cpp
}

pub(crate) fn reset_driver_phase_trace_like_cpp(session: &mut WorldSession) {
    session.core.driver_phase_trace_like_cpp.clear();
}

// persistence/load_authority
pub(crate) fn fixture_begin_trait_config_authority_load_like_cpp(session: &mut WorldSession) {
    let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
        runtime.begin_trait_authority_load_like_cpp();
    });
    session
        .core
        .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
}

pub(crate) fn fixture_complete_trait_config_authority_load_like_cpp(
    session: &mut WorldSession,
    configs: impl IntoIterator<Item = (i32, i32, i32, i32)>,
    entries_empty: bool,
) -> bool {
    session
        .core
        .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    let mut exact_configs = BTreeMap::new();
    for (config_id, config_type, specialization_id, combat_flags) in configs {
        if config_id <= 0
            || exact_configs
                .insert(
                    config_id,
                    (config_type, specialization_id, combat_flags).into(),
                )
                .is_some()
        {
            fixture_begin_trait_config_authority_load_like_cpp(session);
            return false;
        }
    }

    session
        .mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.complete_trait_authority_load_like_cpp(exact_configs, entries_empty);
        })
        .is_some()
}

// spell_state/cast
pub(crate) fn represented_can_duel_spell_casts_like_cpp(
    session: &WorldSession,
) -> &[RepresentedCanDuelSpellCastLikeCpp] {
    session
        .social
        .represented_can_duel_spell_casts_for_test_like_cpp()
}

pub(crate) fn represented_talent_respec_visual_spell_casts_like_cpp(
    session: &WorldSession,
) -> &[RepresentedTalentRespecVisualSpellCastLikeCpp] {
    &session
        .fixtures
        .progression
        .represented_talent_respec_visual_spell_casts_like_cpp
}

// spell_state/spell_publication
pub(crate) fn set_represented_trade_spell_like_cpp_for_test(
    session: &mut WorldSession,
    spell_id: u32,
    cast_item_guid: Option<ObjectGuid>,
) {
    let _ = s13::mutate_player_trade_state_like_cpp(session, |state| {
        if let Some(state) = state {
            state.spell_id = spell_id;
            state.spell_cast_item_guid = cast_item_guid;
        }
    });
}

pub(crate) fn represented_trade_spell_like_cpp(session: &WorldSession) -> u32 {
    wow_world_social::player_trade_state_snapshot_like_cpp(&session.core, &session.social)
        .flatten()
        .map_or(0, |state| state.spell_id)
}

// action_bar_adapter
pub(crate) fn set_active_player_local_flags_like_cpp(session: &mut WorldSession, flags: u32) {
    let _ = crate::session::hub_mut(session).mutate_active_player_update_state_like_cpp(|state| {
        state.active_local_flags = flags;
    });
    wow_world_entities::sync_current_player_session_visibility_detection_like_cpp(session);
}

// collections/operations
pub(crate) fn represented_auction_place_bids_like_cpp(
    session: &WorldSession,
) -> &[RepresentedAuctionPlaceBidLikeCpp] {
    session.inventory.represented_auction_place_bids_like_cpp()
}

// lifecycle/logout
pub(crate) async fn save_disconnect_player_to_db_like_cpp(
    session: &mut WorldSession,
) -> crate::FinalizationReport {
    let generators = s12::id_gens(&session);
    let creature_spawns =
        crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session);
    let graveyards = session.catalogs.graveyard_store().cloned();
    wow_world_application::finalize_session_with_resurrection_catalogs(
        session,
        FinalizationMode::Disconnect,
        generators.item.as_ref(),
        wow_world_entities::ResurrectionOperationCatalogs {
            item_guid_generator: generators.item.as_ref(),
            creature_spawns: &creature_spawns,
            graveyards: graveyards.as_deref(),
        },
    )
    .await
}

// movement/state/spline_progression
pub(crate) fn move_spline_done_taxi_events_like_cpp(
    session: &WorldSession,
) -> &[MoveSplineDoneTaxiEventLikeCpp] {
    &session
        .fixtures
        .teleport
        .move_spline_done_taxi_events_like_cpp
}

// player_items/items
pub(crate) fn set_vendor_buy_item_test_override_like_cpp(
    session: &mut WorldSession,
    item: VendorBuyItemTestOverrideLikeCpp,
) {
    session
        .interaction
        .set_vendor_buy_item_test_override_like_cpp(item);
}

// player_presentation
pub(crate) fn represented_force_deselects_like_cpp(
    session: &WorldSession,
) -> &[RepresentedForceDeselectLikeCpp] {
    session
        .social
        .represented_force_deselects_for_test_like_cpp()
}

// quest/objectives
pub(crate) async fn drain_represented_quest_objective_progress_like_cpp(
    session: &mut WorldSession,
) {
    let Some(generator) =
        crate::handlers::test_support::session_helpers::item_guid_gen_for_bridge(session)
    else {
        return;
    };
    session
        .drain_represented_quest_objective_progress_with_generator_like_cpp(generator.as_ref())
        .await;
}

// quest/persistence
pub(crate) fn current_player_xp_persistence_request_like_cpp(
    session: &WorldSession,
    level_changed: bool,
    rest_info_changed: bool,
    guid_counter: u64,
) -> wow_persistence::PlayerXpPersistenceRequestLikeCpp {
    let player_flags = wow_world_quest::QuestRewardCx::resolved_player_flags_for_rest_state_save_from_access_like_cpp(
        &session
            .core
            .xp_gain_access_like_cpp(&session.catalogs, &session.config),
        &session.lifecycle,
        cfg!(test),
        &session.fixtures.progression.rest_mgr_test_fixture_like_cpp,
    )
    .unwrap_or_else(|| {
        session
            .lifecycle
            .represented_loaded_player_flags_for_test_like_cpp()
            .unwrap_or(0)
    });
    wow_persistence::PlayerXpPersistenceRequestLikeCpp {
        player_guid: guid_counter,
        level_changed,
        level: crate::session::hub_ref(session).player_level_like_cpp(),
        xp: crate::session::hub_ref(session).player_xp_like_cpp(),
        rest: rest_info_changed.then(|| wow_persistence::PlayerXpRestStateSaveLikeCpp {
            rest_state: crate::session::hub_ref(session).represented_xp_rest_state_like_cpp(),
            player_flags,
            rest_bonus: wow_entities::sanitize_rest_bonus_like_cpp(
                crate::session::hub_ref(session).represented_xp_rest_bonus_like_cpp(),
            ),
        }),
    }
}

// spell_state/aura/spell_hit_authority
pub(crate) fn mutate_player_aura_subsystem_like_cpp<R>(
    session: &mut WorldSession,
    mutate: impl FnOnce(&mut wow_entities::AuraSubsystem) -> R,
) -> Option<R> {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.mutate_player_aura_subsystem_like_cpp(&mut hub, mutate)
}

// stand_state_adapter
pub(crate) fn represented_titan_grip_penalty_actions_like_cpp(
    session: &WorldSession,
) -> &[TitanGripPenaltyAction] {
    session
        .inventory
        .represented_titan_grip_penalty_actions_for_test_like_cpp()
}

// trade_adapter
pub(crate) fn represented_trade_item_like_cpp(
    session: &WorldSession,
    slot: u8,
) -> Option<ObjectGuid> {
    (slot < TRADE_SLOT_COUNT_LIKE_CPP)
        .then(|| {
            wow_world_social::player_trade_state_snapshot_like_cpp(&session.core, &session.social)
                .flatten()
                .and_then(|state| state.items[slot as usize])
        })
        .flatten()
}
