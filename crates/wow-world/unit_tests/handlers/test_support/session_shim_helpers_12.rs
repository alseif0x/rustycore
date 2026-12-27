// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scoped free helpers retired from the 5 remaining handler `#[cfg(test)]` methods
//! and `src/session/test_support/operations.rs` (Wave B).

use crate::handlers::test_support::session_shim_helpers_13 as s13;
use crate::handlers::test_support::session_shim_helpers_14 as s14;
use std::sync::Arc;

use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_data::{
    AreaTriggerDb2Store, AreaTriggerScriptStoreLikeCpp, AreaTriggerStore, BattlemasterListStore,
    EmotesStore, EmotesTextStore, PlayerStatSystemProjectionLikeCpp, TavernAreaTriggerStoreLikeCpp,
};
use wow_entities::Player;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::TRADE_SLOT_COUNT_LIKE_CPP;
use wow_packet::packets::movement::MovementInfo;

use crate::session::hub_support::RepresentedPlayerGearStatsLikeCpp;
use crate::session::{
    AreaTriggerCatalogsLikeCpp, ChatPolicyCatalogsLikeCpp, PlayerBootstrapCatalogsLikeCpp,
    PlayerGridLoadOutcomeLikeCpp, PlayerRestRatePolicyLikeCpp, ProgressionCatalogsLikeCpp,
    SessionHandlerCatalogsLikeCpp, SessionIdGeneratorsLikeCpp, SupportFeaturePolicyLikeCpp,
    WorldSession,
};

const REST_OFFLINE_WILDERNESS_BUBBLE_LIKE_CPP: f32 = 0.031;
const REST_OFFLINE_TAVERN_OR_CITY_BUBBLE_LIKE_CPP: f32 = 0.125;
const REST_ONLINE_INGAME_BUBBLE_LIKE_CPP: f32 = 0.125;

// handlers/character/query
pub(crate) async fn handle_quest_giver_status_multiple_query(session: &mut WorldSession) {
    let catalogs = s14::handler_catalogs(&session);
    session
        .handle_quest_giver_status_multiple_query_with_catalog_like_cpp(
            catalogs.quest_info.as_ref(),
        )
        .await;
}

pub(crate) async fn handle_quest_giver_status_tracked_query(
    session: &mut WorldSession,
    pkt: WorldPacket,
) {
    let catalogs = s14::handler_catalogs(&session);
    session
        .handle_quest_giver_status_tracked_query_with_catalog_like_cpp(
            catalogs.quest_info.as_ref(),
            pkt,
        )
        .await;
}

// handlers/character/stats
pub(crate) fn player_stat_system_projection_like_cpp(
    session: &mut WorldSession,
    race: u8,
    class: u8,
    level: u8,
    gear: &RepresentedPlayerGearStatsLikeCpp,
) -> Option<PlayerStatSystemProjectionLikeCpp> {
    session
        .stats_application_cx_like_cpp()
        .player_stat_system_projection_like_cpp(race, class, level, gear)
}

// handlers/entities/corpse
pub(crate) async fn handle_request_cemetery_list(session: &mut WorldSession, pkt: WorldPacket) {
    let store = session
        .catalogs
        .graveyard_store()
        .cloned()
        .unwrap_or_else(|| Arc::new(wow_data::GraveyardStore::default()));
    wow_world_entities::handle_request_cemetery_list_with_catalog_like_cpp(
        session,
        store.as_ref(),
        pkt,
    )
    .await;
}

// handlers/movement/ops_1
pub(crate) async fn handle_movement(session: &mut WorldSession, pkt: WorldPacket) {
    let area_trigger_catalogs = area_trigger_catalogs_for_test_like_cpp(session);
    let creature_spawn_catalogs =
        crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session);
    let progression = progression_catalogs_for_test_like_cpp(session);
    let item_guid_generator = id_generators_for_test_like_cpp(session).item;
    wow_world_entities::handle_movement_with_catalogs_like_cpp(
        session,
        &area_trigger_catalogs,
        &creature_spawn_catalogs,
        &progression,
        &SessionHandlerCatalogsLikeCpp::default().player_grid_loader,
        pkt,
        item_guid_generator.as_ref(),
    )
    .await;
}

pub(crate) async fn handle_movement_info_like_cpp(
    session: &mut WorldSession,
    opcode: Option<ClientOpcodes>,
    info: MovementInfo,
) {
    let area_trigger_catalogs = area_trigger_catalogs_for_test_like_cpp(session);
    let creature_spawn_catalogs =
        crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session);
    let progression = progression_catalogs_for_test_like_cpp(session);
    let item_guid_generator = id_generators_for_test_like_cpp(session).item;
    wow_world_entities::handle_movement_info_with_catalogs_like_cpp(
        session,
        &area_trigger_catalogs,
        &creature_spawn_catalogs,
        &progression,
        &SessionHandlerCatalogsLikeCpp::default().player_grid_loader,
        opcode,
        info,
        item_guid_generator.as_ref(),
    )
    .await;
}

// handlers/travel/travel
pub(crate) fn worldport_catalogs_for_test(session: &WorldSession) -> SessionHandlerCatalogsLikeCpp {
    let manager = session.core.canonical_map_manager.clone();
    let mut catalogs = s14::handler_catalogs(&session);
    // These fixtures install their objects directly on the admitted map.
    catalogs.player_grid_loader = Arc::new(move |map, instance, _| {
        let available = manager
            .as_ref()
            .and_then(|m| m.lock().ok())
            .is_some_and(|m| instance.is_some_and(|id| m.find_map(u32::from(map), id).is_some()));
        PlayerGridLoadOutcomeLikeCpp {
            map_unavailable: !available,
            ..Default::default()
        }
    });
    catalogs
}

pub(crate) async fn handle_world_port_response(session: &mut WorldSession, pkt: WorldPacket) {
    let catalogs = worldport_catalogs_for_test(session);
    session
        .handle_world_port_response_with_catalogs_like_cpp(
            &catalogs.creature_spawns,
            &catalogs.player_grid_loader,
            &wow_data::trait_tree::TraitNodeEntryStore::from_entries([]),
            catalogs.id_generators.item.as_ref(),
            pkt,
        )
        .await;
}

// session/test_support/operations
pub(crate) fn initial_player_fixture_like_cpp(session: &WorldSession) -> Option<Player> {
    crate::session::build_initial_player_for_owner_for_test(
        session,
        wow_map::MapKey::new(u32::from(session.core.player_map_id_like_cpp()), 0),
        None,
    )
}

pub(crate) fn adopt_registered_canonical_player_fixture_like_cpp(
    session: &mut WorldSession,
) -> bool {
    let Some(guid) = session.player_guid() else {
        return false;
    };
    let Some(manager) = session.core.canonical_map_manager.as_ref().map(Arc::clone) else {
        return false;
    };
    let Ok(mut manager) = manager.lock() else {
        return false;
    };
    let Ok(handle) = manager.adopt_active_player_like_cpp(guid) else {
        return false;
    };
    drop(manager);
    session.core.player_handle_like_cpp = Some(handle);
    session.core.player_identity_bootstrap_like_cpp = None;
    session.core.with_owned_player_like_cpp(Player::guid) == Some(guid)
}

pub(crate) fn id_generators_for_test_like_cpp(
    session: &WorldSession,
) -> SessionIdGeneratorsLikeCpp {
    let defaults = SessionIdGeneratorsLikeCpp::default();
    SessionIdGeneratorsLikeCpp {
        player: session
            .core
            .guid_generator
            .clone()
            .unwrap_or(defaults.player),
        item: session
            .core
            .item_guid_generator_like_cpp
            .clone()
            .unwrap_or(defaults.item),
        equipment_set: session
            .core
            .equipment_set_guid_generator_like_cpp
            .clone()
            .unwrap_or(defaults.equipment_set),
        void_storage_item: session
            .core
            .void_storage_item_id_generator_like_cpp
            .clone()
            .unwrap_or(defaults.void_storage_item),
    }
}

pub(crate) fn emotes_store_for_test_like_cpp(session: &WorldSession) -> Option<&Arc<EmotesStore>> {
    session.catalogs.emotes_store.as_ref()
}

pub(crate) fn emotes_text_store_for_test_like_cpp(
    session: &WorldSession,
) -> Option<&Arc<EmotesTextStore>> {
    session.catalogs.emotes_text_store.as_ref()
}

pub(crate) fn player_bootstrap_catalogs_for_test_like_cpp(
    session: &WorldSession,
) -> PlayerBootstrapCatalogsLikeCpp {
    let mut catalogs = PlayerBootstrapCatalogsLikeCpp::default();
    if let Some(store) = &session
        .catalogs
        .player_bootstrap_catalog_test_fixture_like_cpp
        .player_create_info_store_like_cpp
    {
        catalogs.create_info = Arc::clone(store);
    }
    if let Some(store) = &session
        .catalogs
        .player_bootstrap_catalog_test_fixture_like_cpp
        .player_create_cast_spell_store_like_cpp
    {
        catalogs.cast_spells = Arc::clone(store);
    }
    if let Some(store) = &session
        .catalogs
        .player_bootstrap_catalog_test_fixture_like_cpp
        .player_create_custom_spell_store_like_cpp
    {
        catalogs.custom_spells = Arc::clone(store);
    }
    catalogs.start_all_spells = session
        .catalogs
        .player_bootstrap_catalog_test_fixture_like_cpp
        .start_all_spells_like_cpp;
    catalogs.start_all_explored = session
        .catalogs
        .player_bootstrap_catalog_test_fixture_like_cpp
        .start_all_explored_like_cpp;
    catalogs.start_all_reputation = session
        .catalogs
        .player_bootstrap_catalog_test_fixture_like_cpp
        .start_all_reputation_like_cpp;
    catalogs
}

pub(crate) fn player_rest_rate_policy_for_test_like_cpp(
    session: &WorldSession,
) -> PlayerRestRatePolicyLikeCpp {
    PlayerRestRatePolicyLikeCpp {
        offline_wilderness: session
            .fixtures
            .progression
            .rest_mgr_test_fixture_like_cpp
            .rest_offline_wilderness_rate_like_cpp,
        offline_tavern_or_city: session
            .fixtures
            .progression
            .rest_mgr_test_fixture_like_cpp
            .rest_offline_tavern_or_city_rate_like_cpp,
        ingame: session
            .fixtures
            .progression
            .rest_mgr_test_fixture_like_cpp
            .rest_ingame_rate_like_cpp,
    }
}

pub(crate) fn chat_policy_catalogs_for_test_like_cpp(
    session: &WorldSession,
) -> ChatPolicyCatalogsLikeCpp {
    ChatPolicyCatalogsLikeCpp {
        addon_channel: session.config.addon_channel_like_cpp,
        fake_message_preventing: session.config.chat_fake_message_preventing_like_cpp,
        strict_link_checking_kick: session.config.chat_strict_link_checking_kick_like_cpp,
        level_requirements: session.config.chat_level_requirements_like_cpp,
        listen_ranges: session.config.chat_listen_ranges_like_cpp,
        flood: session.config.chat_flood_config_like_cpp,
        party_raid_warnings: session.config.party_raid_warnings_like_cpp,
    }
}

pub(crate) fn area_trigger_catalogs_for_test_like_cpp(
    session: &WorldSession,
) -> AreaTriggerCatalogsLikeCpp {
    AreaTriggerCatalogsLikeCpp {
        db2: session
            .catalogs
            .area_trigger_db2_store
            .clone()
            .unwrap_or_else(|| Arc::new(AreaTriggerDb2Store::from_entries([]))),
        destinations: session
            .catalogs
            .area_trigger_store
            .clone()
            .unwrap_or_else(|| Arc::new(AreaTriggerStore::default())),
        scripts: session
            .catalogs
            .area_trigger_script_store
            .clone()
            .unwrap_or_else(|| Arc::new(AreaTriggerScriptStoreLikeCpp::default())),
        taverns: session
            .catalogs
            .tavern_area_trigger_store
            .clone()
            .unwrap_or_else(|| Arc::new(TavernAreaTriggerStoreLikeCpp::default())),
        script_dispatcher: crate::session::area_trigger_script_dispatcher_for_test(session),
    }
}

pub(crate) fn battlemaster_list_store_for_test_like_cpp(
    session: &WorldSession,
) -> Option<&Arc<BattlemasterListStore>> {
    session.catalogs.battlemaster_list_store.as_ref()
}

pub(crate) fn set_represented_cinematic_like_cpp_for_test(
    session: &mut WorldSession,
    cinematic_id: Option<u32>,
) {
    let _ = crate::session::hub_mut(session).with_player_cinematic_state_like_cpp(|state| {
        match cinematic_id {
            Some(cinematic_id) => state.begin_cinematic_like_cpp(cinematic_id, [0; 8]),
            None => {
                state.end_cinematic_like_cpp();
            }
        }
    });
}

pub(crate) fn set_represented_movie_like_cpp_for_test(
    session: &mut WorldSession,
    movie_id: Option<u32>,
) {
    let _ = crate::session::hub_mut(session)
        .with_player_cinematic_state_like_cpp(|state| state.set_movie_like_cpp(movie_id));
}

pub(crate) fn support_feature_policy_for_test_like_cpp(
    session: &WorldSession,
) -> SupportFeaturePolicyLikeCpp {
    let (support_enabled, tickets_enabled, bugs_enabled, complaints_enabled, suggestions_enabled) =
        session
            .interaction
            .support_feature_values_for_test_like_cpp();
    SupportFeaturePolicyLikeCpp {
        support_enabled,
        tickets_enabled,
        bugs_enabled,
        complaints_enabled,
        suggestions_enabled,
        character_undelete_enabled: session
            .config
            .feature_system_character_undelete_enabled_like_cpp,
        bpay_store_enabled: session.config.feature_system_bpay_store_enabled_like_cpp,
        max_characters_per_realm: session.config.characters_per_realm_like_cpp,
        declined_names_used: session.config.declined_names_used_like_cpp,
        ..Default::default()
    }
}

pub(crate) fn set_loot_money_persistence_test_result_like_cpp(
    session: &mut WorldSession,
    success: bool,
) {
    session
        .lifecycle
        .set_loot_money_persistence_test_result_like_cpp(Some(success));
}

pub(crate) fn clear_loot_money_persistence_test_result_like_cpp(session: &mut WorldSession) {
    session
        .lifecycle
        .set_loot_money_persistence_test_result_like_cpp(None);
}

pub(crate) fn fixture_set_xp_rest_bonus_like_cpp(
    session: &mut WorldSession,
    rest_bonus: f32,
) -> u8 {
    let wow_world_core::session::state::SessionFixtures {
        identity,
        progression,
        movement,
        ..
    } = &mut session.fixtures;
    let player = session
        .core
        .xp_gain_access_like_cpp(&session.catalogs, &session.config);
    wow_world_quest::QuestRewardCx::set_represented_xp_rest_bonus_from_selected_access_like_cpp(
        player,
        &session.social,
        &session.config,
        cfg!(test),
        &identity.player_level,
        &movement.player_position,
        &progression.player_next_level_xp,
        &mut progression.rest_mgr_test_fixture_like_cpp,
        rest_bonus,
    )
}

pub(crate) fn fixture_apply_offline_xp_rest_bonus_like_cpp(
    session: &mut WorldSession,
    policy: &PlayerRestRatePolicyLikeCpp,
    logout_time_secs: u64,
    now_secs: u64,
    was_logout_resting: bool,
) -> f32 {
    if logout_time_secs == 0 {
        return 0.0;
    }
    let Some(time_diff) = now_secs.checked_sub(logout_time_secs) else {
        return 0.0;
    };
    if time_diff == 0 {
        return 0.0;
    }

    let bubble = if was_logout_resting {
        REST_OFFLINE_TAVERN_OR_CITY_BUBBLE_LIKE_CPP * policy.offline_tavern_or_city
    } else {
        REST_OFFLINE_WILDERNESS_BUBBLE_LIKE_CPP * policy.offline_wilderness
    };
    let Some(extra_per_sec) =
        crate::session::hub_ref(session).calc_represented_xp_rest_extra_per_sec_like_cpp(bubble)
    else {
        return 0.0;
    };
    let extra = time_diff as f32 * extra_per_sec;
    let _ = crate::handlers::test_support::session_helpers::add_rep_xp_rest_bonus(session, extra);
    extra
}

fn mutate_rest_state<R>(
    session: &mut WorldSession,
    f: impl FnOnce(&mut wow_entities::PlayerRestState) -> R,
) -> Option<R> {
    if session.core.player_handle_like_cpp.is_none() {
        let mut state = crate::session::hub_ref(session).player_rest_state_snapshot_like_cpp()?;
        let result = f(&mut state);
        return crate::handlers::test_support::progression_helpers::replace_rest_state(
            session, state,
        )
        .then_some(result);
    }
    session
        .core
        .with_owned_player_mut_like_cpp(|player| player.mutate_rest_state_like_cpp(f))
}

pub(crate) fn fixture_update_online_xp_rest_bonus_like_cpp(
    session: &mut WorldSession,
    policy: &PlayerRestRatePolicyLikeCpp,
    now_secs: u64,
) -> (f32, u8) {
    let Some(rest_time) = crate::session::hub_ref(session)
        .player_rest_state_snapshot_like_cpp()
        .map(|state| state.rest_time_secs_like_cpp())
    else {
        return (0.0, 0);
    };
    if rest_time == 0 {
        return (0.0, 0);
    }
    let Some(time_diff) = now_secs.checked_sub(rest_time) else {
        return (0.0, 0);
    };
    if time_diff < 10 {
        return (0.0, 0);
    }

    if mutate_rest_state(session, |state| state.set_rest_time_secs_like_cpp(now_secs)).is_none() {
        return (0.0, 0);
    }
    let bubble = REST_ONLINE_INGAME_BUBBLE_LIKE_CPP * policy.ingame;
    let Some(extra_per_sec) =
        crate::session::hub_ref(session).calc_represented_xp_rest_extra_per_sec_like_cpp(bubble)
    else {
        return (0.0, 0);
    };
    let extra = time_diff as f32 * extra_per_sec;
    let nested_mask =
        crate::handlers::test_support::session_helpers::add_rep_xp_rest_bonus(session, extra);
    (extra, nested_mask)
}

pub(crate) fn progression_catalogs_for_test_like_cpp(
    session: &WorldSession,
) -> ProgressionCatalogsLikeCpp {
    let mut catalogs = ProgressionCatalogsLikeCpp::default();
    if let Some(table) = &session.catalogs.player_xp_table {
        catalogs.player_xp = Arc::clone(table);
    }
    if let Some(store) = &session.catalogs.exploration_base_xp_store {
        catalogs.exploration_base_xp = Arc::clone(store);
    }
    catalogs.exploration_xp_rate = session.config.exploration_xp_rate_like_cpp;
    catalogs.min_discovered_scaled_xp_ratio =
        session.config.min_discovered_scaled_xp_ratio_like_cpp;
    catalogs
}

pub(crate) fn install_detached_canonical_player_for_test_like_cpp(
    session: &mut WorldSession,
) -> bool {
    let Some(position) = session.fixtures.movement.player_position else {
        return false;
    };
    crate::session::install_detached_canonical_player_from_session_for_test(session, position)
}

pub(crate) fn set_represented_trade_item_like_cpp_for_test(
    session: &mut WorldSession,
    slot: u8,
    item_guid: ObjectGuid,
) {
    let _ = s13::mutate_player_trade_state_like_cpp(session, |state| {
        if slot < TRADE_SLOT_COUNT_LIKE_CPP
            && let Some(state) = state
        {
            state.items[slot as usize] = Some(item_guid);
        }
    });
}

pub(crate) use adopt_registered_canonical_player_fixture_like_cpp as adopt_player;
pub(crate) use fixture_apply_offline_xp_rest_bonus_like_cpp as apply_offline_rest;
pub(crate) use fixture_update_online_xp_rest_bonus_like_cpp as update_online_rest;
pub(crate) use id_generators_for_test_like_cpp as id_gens;
pub(crate) use set_loot_money_persistence_test_result_like_cpp as set_loot_money_res;
