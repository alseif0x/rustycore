// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::HashMap;

use wow_constants::currency::CurrencyGainSourceLikeCpp;
use wow_core::ObjectGuid;
use wow_data::{
    ServersideSpellInfoLikeCpp, SpellAreaLikeCpp, SpellLinkedTypeLikeCpp, SpellProcEntryLikeCpp,
};
use wow_entities::{PlayerResurrectionRequestLikeCpp, PlayerSpellRuntimeState};
use wow_world_core::session::PlayerCurrencyDelta;
use wow_world_quest::{
    RepresentedPushQuestToPartyOutcomeLikeCpp, RepresentedQuestConfirmAcceptLikeCpp,
    RepresentedQuestPushResultResponseLikeCpp,
};

use crate::handlers::test_support::session_helpers::{mutate_quest_gameplay, player_res_snapshot};
use crate::session::mailbox::GameEventQuestCompleteClientOutcomeLikeCpp;
use crate::session::{
    RepresentedQuestRewardMailLikeCpp, RepresentedQuestRewardReputationLikeCpp,
    RepresentedQuestRewardSpellCastLikeCpp, RepresentedQuestRewardTalentPointsLikeCpp,
    RepresentedQuestRewardTitleLikeCpp, WorldSession,
};

// quest/rewards
pub(crate) fn rep_quest_reward_skill_updates(session: &WorldSession) -> &[(u32, u32)] {
    session
        .quest_state
        .fixture_represented_quest_reward_skill_updates_like_cpp()
}

pub(crate) fn rep_quest_reward_spell_casts(
    session: &WorldSession,
) -> &[RepresentedQuestRewardSpellCastLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_reward_spell_casts_like_cpp()
}

pub(crate) fn rep_quest_reward_titles(
    session: &WorldSession,
) -> &[RepresentedQuestRewardTitleLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_reward_titles_like_cpp()
}

pub(crate) fn rep_quest_reward_talent_points(
    session: &WorldSession,
) -> &[RepresentedQuestRewardTalentPointsLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_reward_talent_points_like_cpp()
}

pub(crate) fn rep_quest_reward_mails(
    session: &WorldSession,
) -> &[RepresentedQuestRewardMailLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_reward_mails_like_cpp()
}

pub(crate) fn rep_quest_reward_reputations(
    session: &WorldSession,
) -> &[RepresentedQuestRewardReputationLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_reward_reputations_like_cpp()
}

pub(crate) async fn notify_game_event_quest_complete(
    session: &mut WorldSession,
    quest_id: u32,
) -> GameEventQuestCompleteClientOutcomeLikeCpp {
    let player = session.core.quest_reward_player_access_like_cpp(
        &session.fixtures.identity.player_race,
        &session.fixtures.identity.player_class,
    );
    player
        .notify_game_event_quest_complete_like_cpp(quest_id)
        .await
}

pub(crate) fn record_rep_rewarded_quest_row(session: &mut WorldSession, quest_id: u32) {
    let _ = mutate_quest_gameplay(session, |state| {
        state.set_rewarded_row_like_cpp(quest_id, true);
    });
}

pub(crate) fn complete_player_quest_status_auth_load(session: &mut WorldSession) {
    let _ = mutate_quest_gameplay(session, |state| {
        state.set_status_authority_complete_like_cpp(true);
    });
}

pub(crate) fn add_rep_quest_reward_talent_points(
    session: &mut WorldSession,
    quest_id: u32,
    points: u32,
) -> bool {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.add_quest_rewarded_talent_points_like_cpp(points);
        })
        .is_some();
    if canonical {
        return true;
    }
    if session.core.player_handle_like_cpp.is_none() {
        session
            .quest_state
            .fixture_record_quest_reward_talent_points_like_cpp(
                RepresentedQuestRewardTalentPointsLikeCpp {
                    quest_id,
                    points,
                    init_talent_for_level_unrepresented: true,
                },
            );
        return true;
    }
    false
}

pub(crate) fn set_rep_daily_quest_completed(
    session: &mut WorldSession,
    quest_id: u32,
    completed: bool,
) {
    let _ = mutate_quest_gameplay(session, |state| {
        state.set_daily_like_cpp(quest_id, completed);
    });
    session.sync_player_registry_state_like_cpp();
}

pub(crate) fn add_currency_quest_reward(
    session: &mut WorldSession,
    currency_id: u32,
    amount: u32,
    gain_source: CurrencyGainSourceLikeCpp,
) -> Result<Option<PlayerCurrencyDelta>, ()> {
    let player = session.core.quest_reward_player_access_like_cpp(
        &session.fixtures.identity.player_race,
        &session.fixtures.identity.player_class,
    );
    wow_world_quest::add_currency_quest_reward_like_cpp(
        &mut session.inventory,
        &player,
        session.catalogs.currency_types_store.as_deref(),
        currency_id,
        amount,
        gain_source,
    )
}

// quest/state
pub(crate) fn rep_bg_leave_requests(session: &WorldSession) -> u32 {
    session
        .fixtures
        .battleground
        .represented_battleground_leave_requests_like_cpp
}

pub(crate) fn temp_pet_unsummon_requests(session: &WorldSession) -> u32 {
    session
        .fixtures
        .pets
        .temporary_pet_unsummon_requests_like_cpp
}

pub(crate) fn move_jump_proc_requests(session: &WorldSession) -> u32 {
    session
        .fixtures
        .movement
        .movement_jump_proc_requests_like_cpp
}

pub(crate) fn move_vis_refresh_requests(session: &WorldSession) -> u32 {
    session
        .quest_state
        .movement_visibility_refresh_requests_like_cpp()
}

pub(crate) fn temp_pet_resummon_requests(session: &WorldSession) -> u32 {
    session
        .fixtures
        .pets
        .temporary_pet_resummon_requests_like_cpp
}

pub(crate) fn rep_timed_quest_removals(session: &WorldSession) -> &[u32] {
    session
        .quest_state
        .fixture_represented_timed_quest_removals_like_cpp()
}

pub(crate) fn rep_quest_push_result_responses(
    session: &WorldSession,
) -> &[RepresentedQuestPushResultResponseLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_push_result_responses_like_cpp()
}

pub(crate) fn rep_quest_confirm_accepts(
    session: &WorldSession,
) -> &[RepresentedQuestConfirmAcceptLikeCpp] {
    session
        .quest_state
        .fixture_represented_quest_confirm_accepts_like_cpp()
}

pub(crate) fn rep_push_quest_to_party_outcomes(
    session: &WorldSession,
) -> &[RepresentedPushQuestToPartyOutcomeLikeCpp] {
    session
        .quest_state
        .fixture_represented_push_quest_to_party_outcomes_like_cpp()
}

pub(crate) fn spell_area_for_quest_bounds(
    session: &WorldSession,
    quest_id: u32,
) -> Vec<&SpellAreaLikeCpp> {
    session
        .catalogs
        .spell_catalogs
        .spell_area_store
        .as_ref()
        .map(|store| store.spell_area_for_quest_map_bounds_like_cpp(quest_id))
        .unwrap_or_default()
}

pub(crate) fn spell_area_for_quest_end_bounds(
    session: &WorldSession,
    quest_id: u32,
) -> Vec<&SpellAreaLikeCpp> {
    session
        .catalogs
        .spell_catalogs
        .spell_area_store
        .as_ref()
        .map(|store| store.spell_area_for_quest_end_map_bounds_like_cpp(quest_id))
        .unwrap_or_default()
}

pub(crate) fn set_rep_res_request(
    session: &mut WorldSession,
    request: PlayerResurrectionRequestLikeCpp,
) -> bool {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| player.set_resurrection_request_like_cpp(request))
        .is_some();
    if canonical || session.core.player_handle_like_cpp.is_none() {
        session
            .fixtures
            .combat
            .represented_resurrection_request_like_cpp = Some(request);
    }
    canonical || session.core.player_handle_like_cpp.is_none()
}

pub(crate) fn rep_res_requested_by(session: &WorldSession, resurrecter: ObjectGuid) -> bool {
    player_res_snapshot(session)
        .and_then(|state| state.request)
        .is_some_and(|request| {
            request.resurrecter != ObjectGuid::EMPTY && request.resurrecter == resurrecter
        })
}

pub(crate) fn set_rep_df_quest(session: &mut WorldSession, quest_id: u32, present: bool) {
    let _ = mutate_quest_gameplay(session, |state| {
        state.set_df_quest_like_cpp(quest_id, present);
    });
    session.sync_player_registry_state_like_cpp();
}

// spell_state/spell
pub(crate) fn set_start_all_spells(session: &mut WorldSession, enabled: bool) {
    session.catalogs.set_start_all_spells_like_cpp(enabled)
}

pub(crate) fn start_all_spells(session: &WorldSession) -> bool {
    session.catalogs.start_all_spells_like_cpp()
}

pub(crate) fn session_serverside_spell(
    session: &WorldSession,
    spell_id: u32,
    difficulty: u32,
) -> Option<&ServersideSpellInfoLikeCpp> {
    session
        .catalogs
        .serverside_spell_like_cpp(spell_id, difficulty)
}

pub(crate) fn spell_has_no_unrep_runtime_hooks(session: &WorldSession, spell_id: u32) -> bool {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.spell_has_no_unrepresented_runtime_hooks_like_cpp(hub, spell_id)
}

pub(crate) fn session_spell_linked(
    session: &WorldSession,
    link_type: SpellLinkedTypeLikeCpp,
    spell_id: u32,
) -> &[i32] {
    session
        .catalogs
        .spell_catalogs
        .spell_linked_store
        .as_ref()
        .and_then(|store| store.get_spell_linked_like_cpp(link_type, spell_id))
        .unwrap_or(&[])
}

pub(crate) fn spell_area_map_bounds(
    session: &WorldSession,
    spell_id: u32,
) -> Vec<&SpellAreaLikeCpp> {
    session
        .catalogs
        .spell_catalogs
        .spell_area_store
        .as_ref()
        .map(|store| store.spell_area_map_bounds_like_cpp(spell_id))
        .unwrap_or_default()
}

pub(crate) fn spell_area_for_area_bounds(
    session: &WorldSession,
    area_id: u32,
) -> Vec<&SpellAreaLikeCpp> {
    session
        .catalogs
        .spell_catalogs
        .spell_area_store
        .as_ref()
        .map(|store| store.spell_area_for_area_map_bounds_like_cpp(area_id))
        .unwrap_or_default()
}

pub(crate) fn session_spell_proc_entry(
    session: &WorldSession,
    spell_id: u32,
    difficulty: u32,
) -> Option<&SpellProcEntryLikeCpp> {
    let store = session.catalogs.spell_catalogs.spell_proc_store.as_ref()?;
    store.spell_proc_entry_with_fallback_like_cpp(spell_id, difficulty, |current_difficulty| {
        session
            .catalogs
            .difficulty_store
            .as_ref()
            .and_then(|difficulties| difficulties.get(current_difficulty))
            .map(|difficulty| u32::from(difficulty.fallback_difficulty_id))
    })
}

pub(crate) fn spells_required_for_spell(session: &WorldSession, spell_id: u32) -> &[u32] {
    session
        .catalogs
        .spell_catalogs
        .spell_required_store
        .as_ref()
        .map(|store| store.spells_required_for_spell_like_cpp(spell_id))
        .unwrap_or(&[])
}

pub(crate) fn is_spell_requiring_spell(
    session: &WorldSession,
    spell_id: u32,
    req_spell: u32,
) -> bool {
    session
        .catalogs
        .spell_catalogs
        .spell_required_store
        .as_ref()
        .map(|store| store.is_spell_requiring_spell_like_cpp(spell_id, req_spell))
        .unwrap_or(false)
}

pub(crate) fn mark_rep_spell_rows_saved(session: &mut WorldSession) -> bool {
    session
        .mutate_player_spell_runtime_like_cpp(
            PlayerSpellRuntimeState::mark_spell_rows_saved_like_cpp,
        )
        .is_some()
}

pub(crate) fn rebase_rep_spells_onto_saved_rows(session: &mut WorldSession) -> bool {
    session
        .mutate_player_spell_runtime_like_cpp(
            PlayerSpellRuntimeState::rebase_onto_saved_rows_like_cpp,
        )
        .is_some()
}

pub(crate) fn rep_spell_trait_def_ids(session: &WorldSession) -> HashMap<i32, i32> {
    wow_world_spell::with_player_spell_runtime_like_cpp(session, |runtime| {
        runtime
            .trait_definition_ids_like_cpp()
            .iter()
            .map(|(&id, &value)| (id, value))
            .collect()
    })
    .unwrap_or_default()
}

pub(crate) fn add_rep_self_res_spell(session: &mut WorldSession, spell_id: i32) {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| player.add_self_res_spell(spell_id))
        .is_some();
    if canonical || session.core.player_handle_like_cpp.is_none() {
        session
            .spell_state
            .add_represented_self_res_spell_for_test_like_cpp(spell_id);
    }
}
