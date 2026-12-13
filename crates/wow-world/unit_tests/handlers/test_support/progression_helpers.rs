// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_helpers::item_guid_gen_for_bridge;
use super::session_helpers::{kill_credit_criteria_tree_with_gen, killed_player_credit_with_gen};
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use std::collections::BTreeSet;
use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_data::AreaTriggerDb2Store;

use crate::session::{
    PLAYER_FLAGS_RESTING_LIKE_CPP, RepresentedCombatStatRecalculationLikeCpp,
    RepresentedQuestObjectiveProgressEventLikeCpp, WorldSession,
};

pub(crate) fn apply_bp_xp_pct_aura(
    session: &mut WorldSession,
    spell_id: i32,
    caster_guid: ObjectGuid,
    effect: &wow_data::SpellEffectInfo,
) -> Result<(), &'static str> {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.apply_represented_battle_pet_xp_pct_aura_like_cpp(&mut hub, spell_id, caster_guid, effect)
}

pub(crate) fn replace_rest_state(
    session: &mut WorldSession,
    state: wow_entities::PlayerRestState,
) -> bool {
    let canonical = super::sf::with_owned_player_mut_for_rest(session, |player| {
        player.set_xp_rest_info_like_cpp(
            state.rest_bonus_like_cpp().clamp(0.0, u32::MAX as f32) as u32,
            state.rest_state_like_cpp(),
        );
        if state.is_location_initialized_like_cpp() {
            if state.is_resting_by_flag_like_cpp() {
                player.set_player_flag(PLAYER_FLAGS_RESTING_LIKE_CPP);
            } else {
                player.remove_player_flag(PLAYER_FLAGS_RESTING_LIKE_CPP);
            }
        }
        player.replace_rest_state_like_cpp(state.clone());
    })
    .is_some();
    if session.core.player_handle_like_cpp.is_none() {
        let rest = &mut session.fixtures.progression.rest_mgr_test_fixture_like_cpp;
        rest.represented_rest_bonus_xp_like_cpp = state.rest_bonus_like_cpp();
        rest.represented_rest_state_xp_like_cpp = state.rest_state_like_cpp();
        rest.represented_rest_flag_mask_like_cpp = state.rest_flag_mask_like_cpp();
        rest.represented_rest_location_initialized_like_cpp =
            state.is_location_initialized_like_cpp();
        rest.represented_defer_rest_flag_sync_like_cpp = state.defers_flag_sync_like_cpp();
        rest.represented_deferred_rest_flag_update_dirty_like_cpp =
            state.deferred_flag_update_dirty_like_cpp();
        rest.represented_inn_area_trigger_id_like_cpp = state.inn_trigger_id_like_cpp();
        rest.represented_rest_time_secs_like_cpp = state.rest_time_secs_like_cpp();
        return true;
    }
    canonical
}

pub(crate) fn set_xp_rest_bonus(session: &mut WorldSession, rest_bonus: f32) -> u8 {
    if session.core.player_handle_like_cpp.is_none() {
        return s12::fixture_set_xp_rest_bonus_like_cpp(session, rest_bonus);
    }
    let at_max = crate::session::hub_ref(session).player_is_at_configured_max_level_like_cpp();
    let raf = session.represented_recruit_a_friend_xp_rest_state_applies_like_cpp();
    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.set_xp_rest_bonus_like_cpp(rest_bonus, at_max, raf)
        })
        .unwrap_or(0)
}

pub(crate) fn apply_offline_rest_bonus(
    session: &mut WorldSession,
    logout_time_secs: u64,
    now_secs: u64,
    was_logout_resting: bool,
) -> f32 {
    let policy = s12::player_rest_rate_policy_for_test_like_cpp(&session);
    session.apply_offline_xp_rest_bonus_with_policy_like_cpp(
        &policy,
        logout_time_secs,
        now_secs,
        was_logout_resting,
    )
}

pub(crate) fn update_online_rest_bonus(session: &mut WorldSession, now_secs: u64) -> (f32, u8) {
    let policy = s12::player_rest_rate_policy_for_test_like_cpp(&session);
    session.update_represented_online_xp_rest_bonus_with_policy_like_cpp(&policy, now_secs)
}

pub(crate) fn tick_online_rest_bonus_roll(
    session: &mut WorldSession,
    now_secs: u64,
    update_roll_passed: bool,
) {
    let policy = s12::player_rest_rate_policy_for_test_like_cpp(&session);
    session.tick_represented_online_xp_rest_bonus_with_roll_and_policy_like_cpp(
        &policy,
        now_secs,
        update_roll_passed,
    );
}

pub(crate) fn revalidate_tavern_resting(session: &mut WorldSession) {
    let db2 = session
        .catalogs
        .area_trigger_db2_store
        .clone()
        .unwrap_or_else(|| Arc::new(AreaTriggerDb2Store::from_entries([])));
    session.revalidate_represented_tavern_resting_with_catalog_like_cpp(db2.as_ref());
}

pub(crate) fn player_flags_for_create(session: &WorldSession) -> (u32, u32) {
    session
        .resolved_player_flags_for_create_like_cpp()
        .unwrap_or_else(|| {
            (
                session
                    .lifecycle
                    .represented_loaded_player_flags_for_test_like_cpp()
                    .unwrap_or(0),
                session
                    .lifecycle
                    .represented_loaded_player_flags_ex_for_test_like_cpp()
                    .unwrap_or(0),
            )
        })
}

pub(crate) async fn killed_player_credit(session: &mut WorldSession, victim_guid: ObjectGuid) {
    let Some(generator) = item_guid_gen_for_bridge(session) else {
        return;
    };
    killed_player_credit_with_gen(session, generator.as_ref(), victim_guid).await;
}

pub(crate) async fn kill_credit_criteria_tree(session: &mut WorldSession, criteria_tree_id: u32) {
    let Some(generator) = item_guid_gen_for_bridge(session) else {
        return;
    };
    kill_credit_criteria_tree_with_gen(session, generator.as_ref(), criteria_tree_id).await;
}

pub(crate) fn set_xp_table(session: &mut WorldSession, table: Arc<Vec<u32>>) {
    session.catalogs.player_xp_table = Some(table);
    let catalogs = s12::progression_catalogs_for_test_like_cpp(&session);
    crate::session::hub_mut(session).refresh_next_level_xp_with_catalogs_like_cpp(&catalogs);
}

pub(crate) fn player_gold(session: &WorldSession) -> u64 {
    super::sf::resolved_money(session)
        .or_else(|| {
            session
                .core
                .player_handle_like_cpp
                .is_none()
                .then_some(session.inventory.player_gold_for_test_like_cpp())
        })
        .expect("test Player money owner must resolve")
}

pub(crate) fn clear_skill_tombstones(session: &mut WorldSession) {
    let Some(records) = crate::session::hub_ref(session).resolved_player_skill_records_like_cpp()
    else {
        return;
    };
    let Some(loaded) = ({
        let (s, h) = crate::session::split_lifecycle_ref(session);
        s.resolved_player_skill_records_loaded_like_cpp(h)
    }) else {
        return;
    };
    let complete = crate::session::hub_ref(session)
        .complete_player_skill_records_like_cpp()
        .is_some();
    let occupied = crate::session::hub_ref(session).complete_player_skill_occupied_slots_like_cpp();
    let _ = crate::handlers::test_support::session_shim_helpers_11::replace_player_skill_runtime_exact_like_cpp(session, records,
        loaded,
        complete,
        occupied,
        BTreeSet::new(),);
}

pub(crate) fn apply_first_login_reputation(session: &mut WorldSession) -> usize {
    let player_bootstrap = s12::player_bootstrap_catalogs_for_test_like_cpp(&session);
    crate::session::hub_mut(session)
        .apply_represented_first_login_reputation_with_catalogs_like_cpp(&player_bootstrap)
}

pub(crate) async fn reputation_changed(session: &mut WorldSession, faction_id: u32, change: i32) {
    session
        .quest_state
        .enqueue_represented_quest_objective_progress_like_cpp(
            RepresentedQuestObjectiveProgressEventLikeCpp::ReputationChanged { faction_id, change },
        );
    crate::handlers::test_support::session_shim_helpers_11::drain_represented_quest_objective_progress_like_cpp(session)
        .await;
}

pub(crate) fn combat_stat_recalcs(
    session: &WorldSession,
) -> &[RepresentedCombatStatRecalculationLikeCpp] {
    session
        .inventory
        .represented_combat_stat_recalculations_for_test_like_cpp()
}
