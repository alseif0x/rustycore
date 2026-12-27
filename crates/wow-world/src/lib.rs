// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World server core: session management, handlers, and world state.

pub(crate) use wow_world_core::battle_pet_account;
pub(crate) mod arena_team_backend;
pub(crate) mod battle_pet_purchase;
pub(crate) mod bg_gameobject_objectives;
pub(crate) mod boss_encounter_dispatch;
pub use boss_encounter_dispatch::clear_scheduled_event_scripts_for_tests_like_cpp;
pub mod canonical_player_access;
mod canonical_player_sync;
mod character_administration;
mod finalization;
pub use finalization::{
    FinalizationDisposition, FinalizationMode, FinalizationOutcome, FinalizationReport,
    FinalizationStep,
};
pub mod conditions;
pub mod entity_update_bridge;
pub mod game_event_live_effects;
pub mod handler_composition;
pub mod handlers;
pub mod loot_persistence;
pub(crate) mod module_policy;
pub use wow_world_core::{
    corpse_load, creature_movement, creature_projection, creature_respawn, pathfinder,
    runtime_plan, terrain,
};
#[allow(dead_code)] // Private decision seam introduced by trainer issue #157.
#[cfg(test)]
#[path = "../unit_tests/canonical_creature_fixtures.rs"]
pub(crate) mod canonical_creature_fixtures;
#[cfg(test)]
#[path = "../unit_tests/handler_contract_tests.rs"]
mod handler_contract_tests;
mod periodic_maintenance;
mod player;
mod player_cast;
pub mod player_choice;
#[path = "session/directory.rs"]
pub mod player_directory;
#[cfg(test)]
#[path = "../unit_tests/player_inventory_test_fixture.rs"]
mod player_inventory_test_fixture;
pub(crate) mod profession;
#[cfg(test)]
#[path = "../unit_tests/selected_spell_fixtures.rs"]
pub(crate) mod selected_spell_fixtures;
pub mod session;
mod session_commands;
mod session_persistence_capabilities;
mod session_policy;
mod session_rules;
pub(crate) mod spell_acquisition;
mod spell_cast_adapter;
#[cfg(test)]
#[path = "../unit_tests/teleport_test_fixtures.rs"]
mod teleport_test_fixtures;
#[cfg(test)]
#[path = "../unit_tests/vendor_trade_persistence_test_fixture.rs"]
mod vendor_trade_persistence_test_fixture;
pub mod weekly_currency_and_bg_reset;
pub mod world_ops_maintenance;

pub use creature_movement::ChaseTargetSnapshotLikeCpp;
pub use pathfinder::WorldMMapPathfinderWorkerLikeCpp;
pub use session::{MMapRuntimeConfigLikeCpp, SharedCanonicalMapManager, WorldSession};
pub use session_policy::{
    ChatFloodConfigLikeCpp, ChatLevelRequirementsLikeCpp, ChatListenRangesLikeCpp,
    LootDropRatesLikeCpp, PacketSpoofConfigLikeCpp, PlayerRegenerationRatesLikeCpp,
    ReputationRatesLikeCpp,
};
pub use wow_world_core::session::DeathPolicyLikeCpp;
pub use wow_world_entities::creature_message_to_set_target_allows_like_cpp;

#[cfg(any(test, feature = "test-fixtures"))]
#[path = "../unit_tests/native_death_test_fixtures.rs"]
mod native_death_test_fixtures;

pub use battle_pet_account::{BattlePetAccountAttachmentLikeCpp, BattlePetAccountRegistryLikeCpp};
pub use game_event_live_effects::{
    GameEventAnnouncementDeliverySummaryLikeCpp, GameEventLiveDeliverySinkLikeCpp,
    fanout_global_game_event_world_state_updates_like_cpp,
    format_localized_event_message_lines_like_cpp,
    install_global_game_event_delivery_sink_like_cpp,
    notify_global_mutated_game_event_maps_visibility_like_cpp,
};
pub use periodic_maintenance::{
    ChannelSaveFlushSummaryLikeCpp, ChannelSaveScheduleLikeCpp, CorpseDecayScheduleLikeCpp,
    PeriodicChannelSaveConfigLikeCpp, PeriodicCorpseDecayConfigLikeCpp,
    PeriodicCorpseDecaySummaryLikeCpp, StartupSocialHydrationSummaryLikeCpp,
    build_periodic_quest_reset_hook_like_cpp,
    build_periodic_quest_reset_hook_with_all_maintenance_like_cpp,
    build_periodic_quest_reset_hook_with_guild_persistence_like_cpp,
    build_periodic_quest_reset_hook_with_maintenance_like_cpp, flush_due_custom_channels_like_cpp,
    hydrate_startup_custom_channels_like_cpp, hydrate_startup_social_state_like_cpp,
    hydrate_startup_social_state_with_support_like_cpp, hydrate_startup_support_tickets_like_cpp,
    rotate_quest_pools_for_kind_like_cpp, rotate_quest_pools_for_kind_with_rng_like_cpp,
    run_periodic_corpse_decay_across_maps_like_cpp,
};
pub use weekly_currency_and_bg_reset::{
    DailyRandomBgResetSummaryLikeCpp, WeeklyCurrencyAndArenaResetSummaryLikeCpp,
    run_daily_random_bg_reset_like_cpp, run_weekly_currency_and_arena_reset_like_cpp,
};
pub use world_ops_maintenance::{
    WorldOpsMaintenanceOutcomeLikeCpp, WorldOpsMaintenanceScheduleLikeCpp,
    build_world_ops_schedule_config_from_env_like_cpp, run_world_ops_maintenance_step_like_cpp,
};
pub use wow_world_instances::hydrate_instance_scripts_from_rows_like_cpp;

/// Install immutable scene catalogs (`scene_template` and `SceneScriptPackage.db2`)
/// used by `AuraEffect::HandlePlayScene` (`SPELL_AURA_PLAY_SCENE = 430`).
pub fn install_scene_stores_like_cpp(
    session: &mut WorldSession,
    templates: std::sync::Arc<wow_data::SceneTemplateStoreLikeCpp>,
    packages: std::sync::Arc<wow_data::Db2IdStore>,
) {
    session.catalogs.scene_template_store = Some(templates);
    session.catalogs.scene_script_package_store = Some(packages);
}

/// Install immutable `BroadcastText.db2` and sibling locale overlay stores onto
/// `session` for `SPELL_EFFECT_SEND_CHAT_MESSAGE` (`284`) -> `Unit::Talk`.
pub fn install_broadcast_text_stores_like_cpp(
    session: &mut WorldSession,
    texts: Option<std::sync::Arc<wow_data::BroadcastTextStore>>,
    locales: std::sync::Arc<wow_data::BroadcastTextLocaleStoreLikeCpp>,
) {
    session.catalogs.broadcast_text_store = texts;
    session.catalogs.broadcast_text_locale_store = Some(locales);
}

/// Install immutable `LiquidType.db2` store onto `session` for terrain liquid
/// resolution (`TerrainInfo::GetLiquidStatus`) and liquid spell auras.
pub fn install_liquid_type_store_like_cpp(
    session: &mut WorldSession,
    store: Option<std::sync::Arc<wow_data::LiquidTypeStore>>,
) {
    session.catalogs.liquid_type_store = store;
}

/// Combined Player recovery timer step (`Player.cpp:1101-1125`):
/// `m_deathTimer` -> `HandleDrowning` -> `UpdateEnchantTime`.
pub(crate) async fn tick_player_death_hazards_and_enchants_like_cpp(
    session: &mut WorldSession,
    diff_ms: u32,
    catalogs: &crate::session::SessionHandlerCatalogsLikeCpp,
) {
    let corpse_catalogs = wow_world_entities::CorpseLifecycleCatalogsLikeCpp {
        item_guid_generator: catalogs.id_generators.item.as_ref(),
        creature_spawns: catalogs.creature_spawns.as_ref(),
        graveyards: catalogs.graveyards.as_ref(),
    };
    wow_world_entities::tick_player_death_and_hazards_like_cpp(session, diff_ms, corpse_catalogs)
        .await;
    if session.core.player_is_strictly_in_world_like_cpp() {
        let _ = wow_world_inventory::tick_player_enchant_time_like_cpp(session, diff_ms);
        let _ = wow_world_inventory::tick_player_item_durations_and_soulbound_trade_like_cpp(
            session, diff_ms,
        );
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = wow_world_entities::tick_player_duel_from_core_like_cpp(&session.core, now_secs);
        let _ = wow_world_creature::tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(
            &session.core,
            diff_ms,
        );
        let tick = wow_world_application::tick_player_online_rest_zone_pvp_and_cinematic_like_cpp(
            session,
            diff_ms,
            now_secs,
            catalogs.player_rest_rates.ingame,
            Some(catalogs.area_triggers.db2.as_ref()),
            &[],
            false,
        );
        if tick.played_time_advanced_secs > 0 {
            let secs = tick.played_time_advanced_secs;
            session
                .lifecycle
                .advance_online_played_time_secs_like_cpp(secs);
        }
        let _ = wow_world_application::tick_player_gameplay_timers_like_cpp(
            session,
            diff_ms,
            now_secs,
            corpse_catalogs,
        )
        .await;
    }
}

/// Install the startup-loaded `QuestPoolMgr` active-quest snapshot onto `session`.
pub fn install_quest_pool_store_like_cpp(
    session: &mut WorldSession,
    store: std::sync::Arc<wow_data::quest::QuestPoolStoreLikeCpp>,
) {
    session.catalogs.quests.pool_store = Some(store);
}

/// Install the startup-loaded `CharTitles.db2` store onto `session` for
/// `Player::RewardQuest` / `HandlePlayerChoiceResponse` `ID -> MaskID` lookup.
pub fn install_char_titles_store_like_cpp(
    session: &mut WorldSession,
    store: std::sync::Arc<wow_data::CharTitlesStore>,
) {
    session.catalogs.char_titles_store = Some(store);
}

pub use player_choice::{
    handle_player_choice_response_for_session_like_cpp,
    install_global_player_choice_store_like_cpp, install_player_choice_store_like_cpp,
    send_player_choice_for_session_like_cpp,
};

/// Install an immutable `ConversationDataStoreLikeCpp` onto `session` for
/// `SPELL_EFFECT_CREATE_CONVERSATION` (`219`) and `SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION` (`267`).
pub fn install_conversation_store_like_cpp(
    session: &mut WorldSession,
    store: std::sync::Arc<wow_data::ConversationDataStoreLikeCpp>,
) {
    session.catalogs.conversation_store = Some(store);
}

/// Install an immutable `SummonPropertiesStore` (`SummonProperties.db2`) onto
/// `session` for `SPELL_EFFECT_SUMMON` (`28`, `Spell::EffectSummonType`).
pub fn install_summon_properties_store_like_cpp(
    session: &mut WorldSession,
    store: std::sync::Arc<wow_data::SummonPropertiesStore>,
) {
    session
        .catalogs
        .spell_catalogs
        .set_summon_properties_store(store);
}

/// Install an immutable `SpellScriptNamesStoreLikeCpp` (`spell_script_names`)
/// onto `session` for spell and aura script dispatch (`ObjectMgr::LoadSpellScriptNames`).
pub fn install_spell_script_names_store_like_cpp(
    session: &mut WorldSession,
    store: std::sync::Arc<wow_data::SpellScriptNamesStoreLikeCpp>,
) {
    session
        .catalogs
        .spell_catalogs
        .set_spell_script_names_store_like_cpp(store);
}

/// Dispatch live `SmartAI::OnSpellClick` (`SMART_EVENT_ON_SPELLCLICK = 73`) after
/// a handled `CMSG_SPELL_CLICK` completes, outside all session/map locks.
pub fn dispatch_spell_click_smart_ai_for_session_like_cpp(
    session: &WorldSession,
    creature_guid: wow_core::ObjectGuid,
    spell_click_handled: bool,
) -> wow_world_creature::SpellClickSmartAiDispatchSummaryLikeCpp {
    wow_world_creature::dispatch_creature_spell_click_smart_ai_from_session_core_like_cpp(
        &session.core,
        creature_guid,
        spell_click_handled,
    )
}
