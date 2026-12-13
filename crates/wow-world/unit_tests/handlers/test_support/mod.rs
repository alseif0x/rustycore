//! Shared test fixtures for handler scenarios under [`crate::handlers`].
//!
//! Extracted from `handlers/misc/tests/mod.rs` under #584 so every domain test
//! module can reach the same entry, packet and session fixtures from anywhere
//! below `handlers/`. Moving fixtures moves no invariant: the production module
//! boundary, its visibility and its owners are untouched.
//!
//! The fixtures live in `entries`, `packets` and `world`; the re-exports below
//! are the prelude that used to sit in `handlers/misc/tests/mod.rs`, including
//! the names that reached the old prelude through `use super::*;` from
//! `handlers::misc`.

pub(crate) mod battle_pet_helpers;
pub(crate) mod continue_login_helpers;
pub(crate) mod entries;
pub(crate) mod handler_shim_helpers;
pub(crate) mod handler_shim_helpers_2;
pub(crate) mod handler_shim_helpers_3;
pub(crate) mod handler_shim_helpers_4;
pub(crate) mod handler_shim_helpers_5;
pub(crate) mod loot_helpers;
pub(crate) mod packets;
pub(crate) mod progression_helpers;
pub(crate) mod quest_handler_helpers;
pub(crate) mod retired_forward_helpers;
mod session_helpers_2;
mod session_helpers_3;
mod session_helpers_4;
mod session_helpers_5;
pub(crate) mod session_melee_helpers;
pub(crate) mod session_save_fixture_helpers;
pub(crate) mod session_shim_helpers_1;
pub(crate) mod session_shim_helpers_10;
pub(crate) mod session_shim_helpers_11;
pub(crate) mod session_shim_helpers_12;
pub(crate) mod session_shim_helpers_13;
pub(crate) mod session_shim_helpers_14;
pub(crate) mod session_shim_helpers_2;
pub(crate) mod session_shim_helpers_3;
pub(crate) mod session_shim_helpers_4;
pub(crate) mod session_shim_helpers_5;
pub(crate) mod session_shim_helpers_6;
pub(crate) mod session_shim_helpers_7;
pub(crate) mod session_shim_helpers_8;
pub(crate) mod session_shim_helpers_9;
pub(crate) mod spell_exec_helpers;
pub(crate) mod spellbook_helpers;
pub(crate) mod split_forward_helpers;
pub(crate) mod world;
pub(crate) mod world_entities_helpers;
pub(crate) use split_forward_helpers as sf;

pub(crate) use crate::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
pub(crate) use crate::session::mailbox::SessionCommand;
pub(crate) use std::collections::{HashMap, HashSet};
pub(crate) use std::sync::{Arc, Mutex, RwLock};
pub(crate) use wow_constants::{
    ClientOpcodes, ItemContext, ServerOpcodes, shared::DifficultyFlags,
};
pub(crate) use wow_core::{ObjectGuid, Position, guid::HighGuid};
pub(crate) use wow_data::area::AREA_FLAG_IS_SUBZONE_LIKE_CPP;
pub(crate) use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestStore, QuestTemplate,
};
pub(crate) use wow_data::{
    DifficultyStore, GraveyardStore, ItemRecord, ItemSearchNameEntry, ItemSearchNameStore,
    ItemSparseTemplateEntry, ItemStatsStore, ItemStore, MapDifficultyEntry, MapDifficultyStore,
    MapEntry, MapStore, SpellStore,
};
pub(crate) use wow_packet::ServerPacket;
pub(crate) use wow_packet::WorldPacket;
pub(crate) use wow_packet::packets::misc::TRADE_STATUS_INITIATED_LIKE_CPP;
pub(crate) use wow_packet::packets::misc::empty_battle_pet_guid_like_cpp;
pub(crate) use wow_social::group::{
    DIFFICULTY_NORMAL_LIKE_CPP, GroupInfo, GroupRegistry, PendingInvites,
};

pub(crate) use wow_handler::{PacketProcessing, SessionStatus};

pub(crate) use entries::*;
pub(crate) use packets::*;
pub(crate) use world::*;

pub(crate) use session_helpers::*;

pub(crate) mod session_helpers {
    pub(crate) use super::battle_pet_helpers::*;
    pub(crate) use super::continue_login_helpers::*;
    pub(crate) use super::handler_shim_helpers::*;
    pub(crate) use super::handler_shim_helpers_2::*;
    pub(crate) use super::handler_shim_helpers_3::*;
    pub(crate) use super::handler_shim_helpers_4::*;
    pub(crate) use super::handler_shim_helpers_5::*;
    pub(crate) use super::loot_helpers::{
        apply_pending_loot_completions, close_stale_loot_view, creature_loot_state,
        ensure_creature_kill_loot, eval_creature_loot_cond, gen_creature_loot,
        gen_creature_loot_items, gen_loot_rand_props, go_chest_group_state,
        group_looters_at_distance, handle_apply_loot_money_cmd, handle_loot_money,
        has_incomplete_quest_item, item_loot_quest_allows, item_loot_quest_allows_player,
        loot_auth_pools, loot_response_for_owner, next_loot_obj_guid, owned_loot_auth_outcome,
        prepare_owned_loot_auth, reconcile_loot_cache, refresh_loot_owner_summary,
        req_remote_loot_winner_store, send_loot_item_push, stored_existing_item_dyn_flags,
        stored_new_item_dyn_flags, sync_creature_loot_canonical, tick_loot_rolls,
        wait_loot_persistence,
    };
    pub(crate) use super::progression_helpers::*;
    pub(crate) use super::quest_handler_helpers::{
        adv_map_start_quest, clear_pending_quest_share, pending_quest_share, push_quest_to_party,
        qg_accept_quest, qg_choose_reward, qg_close_quest, qg_complete_quest, qg_request_reward,
        qg_status_query, quest_confirm_accept, quest_log_remove, quest_poi_query,
        quest_push_result, req_world_quest_update, set_pending_quest_share,
    };
    pub(crate) use super::retired_forward_helpers::*;
    pub(crate) use super::session_helpers_2::*;
    pub(crate) use super::session_helpers_3::*;
    pub(crate) use super::session_helpers_4::*;
    pub(crate) use super::session_helpers_5::*;
    pub(crate) use super::session_melee_helpers::*;
    pub(crate) use super::session_save_fixture_helpers as ssf;
    pub(crate) use super::session_shim_helpers_1::*;
    pub(crate) use super::session_shim_helpers_2::*;
    pub(crate) use super::session_shim_helpers_3::*;
    pub(crate) use super::session_shim_helpers_4::*;
    pub(crate) use super::session_shim_helpers_5::*;
    pub(crate) use super::session_shim_helpers_6::*;
    pub(crate) use super::session_shim_helpers_7::*;
    pub(crate) use super::session_shim_helpers_8::*;
    pub(crate) use super::session_shim_helpers_9::*;
    pub(crate) use super::session_shim_helpers_10::*;
    pub(crate) use super::session_shim_helpers_11 as s11;
    pub(crate) use super::session_shim_helpers_12 as s12;
    pub(crate) use super::session_shim_helpers_13 as s13;
    pub(crate) use super::session_shim_helpers_14 as s14;
    pub(crate) use super::spell_exec_helpers::*;
    pub(crate) use super::spellbook_helpers::*;
    pub(crate) use super::split_forward_helpers::*;
    pub(crate) use super::world_entities_helpers::*;

    pub(crate) async fn handle_area_trigger_for_test(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let catalogs = crate::handlers::test_support::session_shim_helpers_12::area_trigger_catalogs_for_test_like_cpp(&session);
        let gens =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        wow_world_instances::handle_area_trigger_with_catalogs_like_cpp(
            session,
            &catalogs,
            gens.item.as_ref(),
            pkt,
        )
        .await;
    }

    pub(crate) fn set_homebind_for_test(
        session: &mut crate::session::WorldSession,
        map_id: u32,
        area_id: u32,
        position: wow_core::Position,
    ) -> bool {
        wow_world_spell::set_represented_homebind_like_cpp(
            session,
            crate::session::RepresentedHomebindLikeCpp {
                map_id,
                area_id,
                position,
            },
        )
    }

    pub(crate) async fn handle_use_toy_for_test(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        let creature_spawn_catalogs = creature_spawn_catalogs(&session);
        wow_world_spell::handle_use_toy_with_generator_like_cpp(
            session,
            generators.item.as_ref(),
            &creature_spawn_catalogs,
            pkt,
        )
        .await;
    }

    pub(crate) fn add_account_toy_for_test(
        session: &mut crate::session::WorldSession,
        item_id: u32,
        is_favorite: bool,
        has_fanfare: bool,
    ) -> bool {
        let (state, mut hub) = crate::session::split_lifecycle_mut(session);
        state.add_account_toy_like_cpp(&mut hub, item_id, is_favorite, has_fanfare)
    }

    pub(crate) fn set_active_cast(
        session: &mut crate::session::WorldSession,
        cast: Option<crate::session::SpellCastState>,
    ) -> bool {
        mutate_cast_exec(session, |state| state.active = cast).is_some()
    }

    pub(crate) fn clear_void_storage(session: &mut crate::session::WorldSession) {
        let (state, mut hub) = crate::session::split_inventory_mut(session);
        state.clear_represented_void_storage_like_cpp(&mut hub)
    }

    pub(crate) fn load_void_row(
        session: &mut crate::session::WorldSession,
        slot: u8,
        item: crate::session::RepresentedVoidStorageItemLikeCpp,
    ) -> bool {
        wow_world_character::load_represented_void_storage_row_like_cpp(session, slot, item)
    }

    pub(crate) fn load_group_by_db_id(
        session: &mut crate::session::WorldSession,
        db_store_id: u32,
    ) -> bool {
        wow_world_character::load_represented_group_by_db_store_id_like_cpp(session, db_store_id)
    }

    pub(crate) fn begin_trait_load(session: &mut crate::session::WorldSession) {
        wow_world_character::begin_represented_trait_config_authority_load_like_cpp(session)
    }

    pub(crate) fn complete_trait_load(
        session: &mut crate::session::WorldSession,
        configs: impl IntoIterator<Item = (i32, i32, i32, i32)>,
        entries_empty: bool,
    ) -> bool {
        wow_world_character::complete_represented_trait_config_authority_load_like_cpp(
            session,
            configs,
            entries_empty,
        )
    }

    pub(crate) fn complete_empty_trait_load(session: &mut crate::session::WorldSession) -> bool {
        complete_trait_load(session, [], true)
    }

    pub(crate) fn assert_empty_trait_load(session: &mut crate::session::WorldSession) {
        assert!(complete_empty_trait_load(session));
    }

    pub(crate) fn install_loot_active_cast(
        session: &mut crate::session::WorldSession,
        player_guid: wow_core::ObjectGuid,
    ) {
        mutate_cast_exec(session, |s| {
            s.active = Some(crate::session::SpellCastState {
                spell_id: 133,
                target_guid: player_guid,
                target_data: wow_entities::SpellCastTargetsLikeCpp {
                    flags: 0x2,
                    unit: player_guid,
                    ..Default::default()
                },
                cast_id: wow_core::ObjectGuid::create_world_object(
                    wow_core::guid::HighGuid::Cast,
                    0,
                    1,
                    0,
                    0,
                    1,
                    7,
                ),
                cast_start_time: std::time::Instant::now(),
                cast_time_ms: 30_000,
                spell_visual: wow_entities::SpellCastVisualLikeCpp {
                    spell_visual_id: 1,
                    script_visual_id: 0,
                },
                metadata: crate::session::SpellCastMetadata::default(),
            });
        });
    }

    pub(crate) fn query_cx(
        session: &mut crate::session::WorldSession,
    ) -> wow_world_character::CharacterQueryHandlerCxLikeCpp<'_> {
        let catalogs = world_query_catalogs(&session).cloned().unwrap_or_default();
        let (lifecycle, hub) = crate::session::split_lifecycle_mut(session);
        wow_world_character::CharacterQueryHandlerCxLikeCpp::new(
            hub,
            std::sync::Arc::new(catalogs),
            lifecycle,
        )
    }

    pub(crate) async fn trainer_buy_spell(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        let selection = bpet_selection_store(&session).cloned().unwrap_or_else(|| {
            std::sync::Arc::new(
                wow_data::battle_pet_selection::BattlePetSelectionStoreLikeCpp::default(),
            )
        });
        wow_world_application::handle_trainer_buy_spell_with_generator_like_cpp(
            session,
            generators.item.as_ref(),
            selection.as_ref(),
            pkt,
        )
        .await;
    }

    pub(crate) fn try_attach_worldport(
        session: &mut crate::session::WorldSession,
        map_id: u32,
        position: wow_core::Position,
    ) -> bool {
        wow_world_instances::try_attach_worldport_destination_like_cpp(session, map_id, position)
    }

    pub(crate) fn prepare_map_entry(
        session: &mut crate::session::WorldSession,
        map_id: u32,
    ) -> Option<wow_map::CreateMapDecision> {
        wow_world_instances::prepare_canonical_map_entry_like_cpp(session, map_id)
    }

    pub(crate) fn ensure_player_owner_for_map(
        session: &mut crate::session::WorldSession,
        key: wow_map::MapKey,
        position: wow_core::Position,
    ) -> bool {
        wow_world_instances::ensure_canonical_player_owner_for_map_like_cpp(session, key, position)
    }

    pub(crate) fn add_instance_enter_time(
        session: &mut crate::session::WorldSession,
        instance_id: u32,
        enter_time: u64,
    ) {
        let (state, mut hub) = crate::session::split_instances_mut(session);
        state.add_instance_enter_time_like_cpp(&mut hub, instance_id, enter_time)
    }

    pub(crate) fn create_map_difficulty_cx(
        session: &crate::session::WorldSession,
        map_id: u32,
        difficulty_id: wow_map::Difficulty,
    ) -> Option<wow_map::CreateMapDifficultyContext> {
        let (state, hub) = crate::session::split_instances_ref(session);
        state.create_map_difficulty_context_like_cpp(hub, map_id, difficulty_id)
    }

    pub(crate) async fn finish_worldport_before_disconnect(
        session: &mut crate::session::WorldSession,
    ) -> bool {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        let creature_spawns = creature_spawn_catalogs(&session);
        wow_world_character::finish_worldport_native_before_disconnect_like_cpp(
            session,
            wow_world_entities::ResurrectionOperationCatalogs {
                item_guid_generator: generators.item.as_ref(),
                creature_spawns: &creature_spawns,
                graveyards: None,
            },
        )
        .await
    }

    pub(crate) fn begin_worldport_post_add(
        session: &mut crate::session::WorldSession,
        map_id: u32,
        position: wow_core::Position,
    ) -> bool {
        wow_world_character::begin_worldport_post_add_like_cpp(session, map_id, position)
    }

    pub(crate) fn account_heirloom_rows(session: &crate::session::WorldSession) -> Vec<(i32, u32)> {
        let (state, hub) = crate::session::split_lifecycle_ref(session);
        state.account_heirloom_active_player_rows_like_cpp(hub)
    }

    pub(crate) fn account_toy_rows(session: &crate::session::WorldSession) -> Vec<i32> {
        let (state, hub) = crate::session::split_lifecycle_ref(session);
        state.account_toy_active_player_rows_like_cpp(hub)
    }

    pub(crate) fn set_owned_group(
        session: &mut crate::session::WorldSession,
        membership: Option<(u64, u8)>,
    ) -> bool {
        let (state, mut hub) = crate::session::split_social_mut(session);
        state.set_owned_player_group_like_cpp(&mut hub, membership)
    }

    pub(crate) fn set_duel_arbiter(
        session: &mut crate::session::WorldSession,
        guid: Option<wow_core::ObjectGuid>,
    ) {
        let (state, mut hub) = crate::session::split_social_mut(session);
        wow_world_social::set_represented_duel_arbiter_guid_like_cpp(&mut hub, state, guid);
    }

    pub(crate) fn set_guild_id(session: &mut crate::session::WorldSession, guild_id: u64) -> bool {
        wow_world_social::set_represented_guild_id_like_cpp(session, guild_id)
    }

    pub(crate) fn gossip_opt(
        gossip_option_id: i32,
        menu_id: u32,
        order_index: u32,
        option_npc: u8,
        action_menu_id: u32,
    ) -> crate::session::GossipOptionInfo {
        crate::session::GossipOptionInfo {
            gossip_option_id,
            menu_id,
            order_index,
            option_npc,
            action_menu_id,
        }
    }

    pub(crate) fn replace_gossip_options(
        session: &mut crate::session::WorldSession,
        options: Vec<crate::session::GossipOptionInfo>,
    ) -> bool {
        wow_world_character::replace_player_gossip_options_like_cpp(session, options)
    }

    pub(crate) fn gossip_option(
        session: &crate::session::WorldSession,
        gossip_option_id: i32,
    ) -> Option<crate::session::GossipOptionInfo> {
        wow_world_character::player_gossip_option_like_cpp(session, gossip_option_id)
    }

    pub(crate) fn creature_gossip_text(
        session: &crate::session::WorldSession,
        creature_entry: u32,
    ) -> Vec<wow_packet::packets::gossip::ClientGossipText> {
        wow_world_quest::represented_creature_gossip_text_like_cpp(session, creature_entry)
    }

    pub(crate) fn visible_other_players(
        session: &crate::session::WorldSession,
        map_id: u16,
        position: &wow_core::Position,
        visibility_radius: f32,
    ) -> Vec<(
        wow_core::ObjectGuid,
        wow_world_core::session::directory::PlayerVisibilityCreateSnapshot,
    )> {
        wow_world_entities::visible_other_players_from_registry_like_cpp(
            session,
            map_id,
            position,
            visibility_radius,
        )
    }

    pub(crate) fn player_phase_shift(
        session: &crate::session::WorldSession,
    ) -> Option<wow_entities::PhaseShift> {
        wow_world_entities::represented_player_phase_shift_like_cpp(session)
    }

    pub(crate) fn can_see_phase_shift(
        session: &crate::session::WorldSession,
        other: &wow_entities::PhaseShift,
    ) -> bool {
        wow_world_entities::can_see_phase_shift_like_cpp(session, other)
    }

    pub(crate) fn visible_resting(session: &crate::session::WorldSession) -> Option<bool> {
        wow_world_entities::resolved_visible_resting_like_cpp(session)
    }

    pub(crate) fn explored_zones(
        session: &crate::session::WorldSession,
    ) -> Option<[u64; wow_entities::PLAYER_EXPLORED_ZONES_SIZE_LIKE_CPP]> {
        wow_world_instances::player_explored_zones_snapshot_like_cpp(session)
    }

    pub(crate) fn update_zone(
        session: &mut crate::session::WorldSession,
        new_zone: u32,
        new_area: u32,
    ) -> bool {
        wow_world_instances::update_zone_represented_like_cpp(session, new_zone, new_area)
    }

    pub(crate) fn update_zone_no_rest_pkt(
        session: &mut crate::session::WorldSession,
        new_zone: u32,
        new_area: u32,
    ) -> bool {
        wow_world_instances::update_zone_represented_without_rest_update_packet_like_cpp(
            session, new_zone, new_area,
        )
    }

    pub(crate) fn apply_create_map_effects(
        session: &mut crate::session::WorldSession,
        map_id: u32,
        decision: &wow_map::CreateMapDecision,
    ) -> crate::session::CreateMapSideEffectApplySummaryLikeCpp {
        wow_world_instances::apply_create_map_side_effects_like_cpp(session, map_id, decision)
    }

    pub(crate) fn create_map_player_cx(
        session: &crate::session::WorldSession,
        map_id: u32,
        map_entry: wow_data::map::MapEntry,
        player_guid: wow_core::ObjectGuid,
    ) -> Option<wow_map::CreateMapPlayerContext> {
        wow_world_instances::create_map_player_context_like_cpp(
            session,
            map_id,
            map_entry,
            player_guid,
        )
    }

    pub(crate) fn recent_instance_id(
        session: &crate::session::WorldSession,
        map_id: u32,
    ) -> Option<u32> {
        let (state, hub) = crate::session::split_instances_ref(session);
        state.resolved_player_recent_instance_id_like_cpp(hub, map_id)
    }

    pub(crate) fn set_recent_instance(
        session: &mut crate::session::WorldSession,
        map_id: u32,
        instance_id: u32,
    ) -> bool {
        let (state, mut hub) = crate::session::split_instances_mut(session);
        state.set_represented_player_recent_instance_like_cpp(&mut hub, map_id, instance_id)
    }

    pub(crate) async fn quest_src_item_non_bound(
        session: &mut crate::session::WorldSession,
        entry_id: u32,
        quest_log_item_id: u32,
        count: u32,
    ) -> Vec<u32> {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        wow_world_quest::apply_quest_source_item_added_non_bound_objective_progress_with_generator_like_cpp(
            session,
            generators.item.as_ref(),
            entry_id,
            quest_log_item_id,
            count,
        )
        .await
    }

    pub(crate) async fn quest_item_added(
        session: &mut crate::session::WorldSession,
        entry_id: u32,
        quest_log_item_id: u32,
        count: u32,
    ) -> Vec<u32> {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        wow_world_quest::apply_quest_item_added_objective_progress_with_generator_like_cpp(
            session,
            generators.item.as_ref(),
            entry_id,
            quest_log_item_id,
            count,
        )
        .await
    }

    pub(crate) async fn quest_src_item_bound(
        session: &mut crate::session::WorldSession,
        quest_store: &wow_data::quest::QuestStore,
        object_id: i32,
        count_i32: i32,
    ) -> Vec<(u32, i32)> {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        wow_world_quest::apply_quest_source_item_bound_objective_progress_for_object_with_generator_like_cpp(
            session,
            generators.item.as_ref(),
            quest_store,
            object_id,
            count_i32,
        )
        .await
    }

    pub(crate) async fn complete_quest_after_add(
        session: &mut crate::session::WorldSession,
        quest: &wow_data::quest::QuestTemplate,
    ) -> bool {
        let Some(generator) = item_guid_gen_for_bridge(&session) else {
            return false;
        };
        wow_world_quest::complete_represented_quest_after_add_with_generator_like_cpp(
            session,
            generator.as_ref(),
            quest,
        )
        .await
    }

    pub(crate) fn mutate_talent_runtime<R>(
        session: &mut crate::session::WorldSession,
        apply: impl FnOnce(&mut wow_entities::PlayerTalentRuntimeState) -> R,
    ) -> Option<R> {
        crate::session::hub_mut(session).mutate_player_talent_runtime_for_test_like_cpp(apply)
    }

    pub(crate) fn update_talent_data_pkt(
        session: &crate::session::WorldSession,
    ) -> wow_packet::packets::misc::UpdateTalentData {
        crate::session::hub_ref(session).represented_update_talent_data_packet_like_cpp()
    }

    pub(crate) fn talent_reset_cost(session: &crate::session::WorldSession) -> Option<u32> {
        crate::session::hub_ref(session).represented_talent_reset_cost_like_cpp()
    }

    pub(crate) fn talent_reset_time(session: &crate::session::WorldSession) -> Option<u64> {
        crate::session::hub_ref(session).represented_talent_reset_time_secs_like_cpp()
    }

    pub(crate) fn talent_reset_hooks(
        session: &crate::session::WorldSession,
    ) -> &[crate::session::RepresentedTalentResetScriptHookLikeCpp] {
        session
            .fixtures
            .progression
            .represented_talent_reset_script_hooks_like_cpp()
    }

    pub(crate) fn talent_respec_events(
        session: &crate::session::WorldSession,
    ) -> &[crate::session::RepresentedTalentRespecCriteriaEventLikeCpp] {
        session
            .fixtures
            .progression
            .represented_talent_respec_criteria_events_like_cpp()
    }

    pub(crate) fn reset_glyphs(session: &mut crate::session::WorldSession) {
        crate::session::hub_mut(session).reset_represented_glyphs_like_cpp()
    }

    pub(crate) fn next_reset_talents_cost(
        session: &crate::session::WorldSession,
        now_secs: u64,
    ) -> Option<u32> {
        crate::session::hub_ref(session).represented_next_reset_talents_cost_like_cpp(now_secs)
    }

    pub(crate) fn talent_runtime_snapshot(
        session: &crate::session::WorldSession,
    ) -> Option<wow_entities::PlayerTalentRuntimeState> {
        crate::session::hub_ref(session).player_talent_runtime_snapshot_like_cpp()
    }

    pub(crate) fn set_talent_reset_state(
        session: &mut crate::session::WorldSession,
        reset_cost: u32,
        reset_time_secs: u64,
    ) -> bool {
        crate::session::hub_mut(session)
            .set_represented_talent_reset_state_like_cpp(reset_cost, reset_time_secs)
    }

    pub(crate) async fn void_storage_unlock(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        wow_world_application::handle_void_storage_unlock_with_generator_like_cpp(
            session,
            generators.item.as_ref(),
            pkt,
        )
        .await;
    }

    pub(crate) async fn void_storage_transfer(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        wow_world_application::handle_void_storage_transfer_with_generators_like_cpp(
            session,
            &generators,
            pkt,
        )
        .await;
    }

    pub(crate) fn load_char_auras(
        session: &mut crate::session::WorldSession,
        aura_rows: impl IntoIterator<Item = crate::session::CharacterAuraRowLikeCpp>,
        effect_rows: impl IntoIterator<Item = crate::session::CharacterAuraEffectRowLikeCpp>,
        timediff_secs: u32,
    ) -> usize {
        wow_world_spell::load_represented_character_auras_like_cpp(
            session,
            aura_rows,
            effect_rows,
            timediff_secs,
        )
    }

    pub(crate) fn apply_mounted_aura(
        session: &mut crate::session::WorldSession,
        spell_id: i32,
        caster_guid: wow_core::ObjectGuid,
        effect: &wow_data::SpellEffectInfo,
    ) -> Result<(), &'static str> {
        wow_world_spell::apply_represented_mounted_aura_like_cpp(
            session,
            spell_id,
            caster_guid,
            effect,
        )
    }

    pub(crate) fn insert_visible_aura(
        session: &mut crate::session::WorldSession,
        aura: crate::session::AuraApplication,
    ) -> bool {
        wow_world_spell::insert_player_visible_aura_like_cpp(session, aura)
    }

    pub(crate) fn set_far_teleport_pending(
        session: &mut crate::session::WorldSession,
        pending: bool,
    ) -> bool {
        crate::session::hub_mut(session).set_represented_far_teleport_pending_like_cpp(pending)
    }

    pub(crate) async fn teleport_with_options(
        session: &mut crate::session::WorldSession,
        new_map: u32,
        new_pos: wow_core::Position,
        options: wow_world_core::session::movement_protocol::TeleportToOptionsLikeCpp,
    ) {
        wow_world_entities::teleport_to_with_options(session, new_map, new_pos, options).await
    }

    pub(crate) async fn teleport_with_options_and_res(
        session: &mut crate::session::WorldSession,
        new_map: u32,
        new_pos: wow_core::Position,
        options: wow_world_core::session::movement_protocol::TeleportToOptionsLikeCpp,
    ) {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        let creature_spawns = creature_spawn_catalogs(&session);
        wow_world_entities::teleport_to_with_options_and_resurrection(
            session,
            new_map,
            new_pos,
            options,
            wow_world_entities::ResurrectionOperationCatalogs {
                item_guid_generator: generators.item.as_ref(),
                creature_spawns: &creature_spawns,
                graveyards: None,
            },
        )
        .await;
    }

    pub(crate) async fn process_delayed_teleport(
        session: &mut crate::session::WorldSession,
    ) -> bool {
        let generators =
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            );
        let creature_spawns = creature_spawn_catalogs(&session);
        wow_world_entities::process_represented_delayed_teleport_after_update_like_cpp(
            session,
            wow_world_entities::ResurrectionOperationCatalogs {
                item_guid_generator: generators.item.as_ref(),
                creature_spawns: &creature_spawns,
                graveyards: None,
            },
        )
        .await
    }

    pub(crate) fn schedule_res_after_teleport(
        session: &mut crate::session::WorldSession,
        request: wow_entities::PlayerResurrectionRequestLikeCpp,
    ) -> bool {
        wow_world_entities::schedule_represented_resurrection_after_teleport(session, request)
    }

    pub(crate) fn delayed_res_after_teleport(
        session: &crate::session::WorldSession,
    ) -> Option<wow_entities::PlayerResurrectionContinuation> {
        player_res_snapshot(session).and_then(|state| state.delayed_after_teleport)
    }

    pub(crate) fn teleport_ack_events(
        session: &crate::session::WorldSession,
    ) -> &[crate::session::MoveTeleportAckEventLikeCpp] {
        &session.fixtures.teleport.move_teleport_ack_events_like_cpp
    }

    pub(crate) fn zone_script_aura_inert(session: &crate::session::WorldSession) -> bool {
        wow_world_spell::represented_update_zone_script_aura_source_is_hit_inert_like_cpp(session)
    }

    pub(crate) fn area_pvp_rule_aura_empty(session: &crate::session::WorldSession) -> bool {
        wow_world_spell::represented_update_area_pvp_rule_aura_source_is_empty_like_cpp(session)
    }

    pub(crate) fn login_passive_spell_gate(
        session: &crate::session::WorldSession,
        spell_id: i32,
    ) -> bool {
        wow_world_spell::represented_login_passive_spell_cast_gate_like_cpp(session, spell_id)
    }

    pub(crate) fn target_spell_hit_inert(
        session: &crate::session::WorldSession,
        spell_id: u32,
        difficulty_id: u8,
    ) -> bool {
        wow_world_spell::player_target_spell_is_hit_inert_like_cpp(session, spell_id, difficulty_id)
    }

    pub(crate) fn has_self_res_spell(
        session: &crate::session::WorldSession,
        spell_id: i32,
    ) -> bool {
        wow_world_spell::has_represented_self_res_spell_like_cpp(session, spell_id)
    }

    pub(crate) fn player_spell_rows(
        session: &crate::session::WorldSession,
    ) -> Vec<wow_world_spell::RepresentedPlayerSpellLikeCpp> {
        let Some(runtime) = wow_world_spell::player_spell_runtime_snapshot_like_cpp(session) else {
            return Vec::new();
        };
        let mut rows = runtime
            .known_spells
            .iter()
            .copied()
            .map(|spell_id| wow_world_spell::RepresentedPlayerSpellLikeCpp {
                spell_id,
                active: true,
                disabled: false,
                dependent: runtime.dependent_known_spells.contains(&spell_id),
                favorite: runtime.favorite_known_spells.contains(&spell_id),
                state: wow_world_spell::RepresentedPlayerSpellStateLikeCpp::Unchanged,
            })
            .collect::<Vec<_>>();
        rows.extend(
            runtime
                .removed_known_spells
                .iter()
                .copied()
                .map(|spell_id| wow_world_spell::RepresentedPlayerSpellLikeCpp {
                    spell_id,
                    active: false,
                    disabled: false,
                    dependent: false,
                    favorite: false,
                    state: wow_world_spell::RepresentedPlayerSpellStateLikeCpp::Removed,
                }),
        );
        rows.sort_by_key(|spell| spell.spell_id);
        rows
    }

    pub(crate) fn mount_source_spell_usable(
        session: &crate::session::WorldSession,
        spell_id: u32,
    ) -> bool {
        let Some(mount) = session
            .catalogs
            .mount_store
            .as_ref()
            .and_then(|store| store.get_by_source_spell_id_like_cpp(spell_id))
        else {
            return false;
        };
        session.represented_meets_player_condition_id_like_cpp(mount.player_condition_id)
    }

    pub(crate) async fn set_loot_spec(
        session: &mut crate::session::WorldSession,
        packet: wow_packet::packets::loot::SetLootSpecialization,
    ) {
        let (loot, hub) = crate::session::split_loot_mut(session);
        wow_world_loot_ops::LootHandlerCxLikeCpp::new(hub, loot)
            .handle_set_loot_specialization(packet)
            .await;
    }

    pub(crate) async fn loot_release(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let entry = crate::session::registry::registered_handler_entries_like_cpp()
            .find(|entry| entry.opcode == wow_constants::ClientOpcodes::LootRelease)
            .expect("registered loot release handler");
        let catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
        (entry.handler)(session, &catalogs, pkt).await;
    }

    pub(crate) async fn loot_unit(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let mut catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
        catalogs.item_valuation = std::sync::Arc::new(item_valuation_catalogs(&session));
        let entry = crate::session::registry::registered_handler_entries_like_cpp()
            .find(|entry| entry.opcode == wow_constants::ClientOpcodes::LootUnit)
            .expect("registered loot unit handler");
        (entry.handler)(session, &catalogs, pkt).await;
    }

    pub(crate) async fn loot_item(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let mut catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
        catalogs.id_generators = std::sync::Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            ),
        );
        let entry = crate::session::registry::registered_handler_entries_like_cpp()
            .find(|entry| entry.opcode == wow_constants::ClientOpcodes::LootItem)
            .expect("registered loot item handler");
        (entry.handler)(session, &catalogs, pkt).await;
    }

    pub(crate) async fn loot_roll(
        session: &mut crate::session::WorldSession,
        roll: wow_packet::packets::loot::LootRoll,
    ) {
        let mut catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
        catalogs.id_generators = std::sync::Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            ),
        );
        catalogs.item_valuation = std::sync::Arc::new(item_valuation_catalogs(&session));
        let mut pkt = wow_packet::WorldPacket::new_empty();
        pkt.write_packed_guid(&roll.loot_obj);
        pkt.write_uint8(roll.loot_list_id);
        pkt.write_uint8(roll.roll_type);
        pkt.reset_read();
        let entry = crate::session::registry::registered_handler_entries_like_cpp()
            .find(|entry| entry.opcode == wow_constants::ClientOpcodes::LootRoll)
            .expect("registered loot roll handler");
        (entry.handler)(session, &catalogs, pkt).await;
    }

    pub(crate) async fn master_loot_item(
        session: &mut crate::session::WorldSession,
        master_loot_item: wow_packet::packets::loot::MasterLootItem,
    ) {
        let mut catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
        catalogs.id_generators = std::sync::Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::id_generators_for_test_like_cpp(
                &session,
            ),
        );
        let mut pkt = wow_packet::WorldPacket::new_empty();
        pkt.write_uint32(master_loot_item.loot.len() as u32);
        pkt.write_packed_guid(&master_loot_item.target);
        for req in &master_loot_item.loot {
            pkt.write_packed_guid(&req.object);
            pkt.write_uint8(req.loot_list_id);
        }
        pkt.reset_read();
        let entry = crate::session::registry::registered_handler_entries_like_cpp()
            .find(|entry| entry.opcode == wow_constants::ClientOpcodes::MasterLootItem)
            .expect("registered master loot item handler");
        (entry.handler)(session, &catalogs, pkt).await;
    }

    pub(crate) fn nearby_entry_dest(
        session: &crate::session::WorldSession,
        effect: &wow_data::SpellEffectInfo,
        caster_position: &wow_core::Position,
        range: f32,
        implicit_conditions: Option<&[wow_data::Condition]>,
    ) -> Option<wow_core::Position> {
        wow_world_spell::represented_nearby_entry_destination_like_cpp(
            session,
            effect,
            caster_position,
            range,
            implicit_conditions,
        )
    }

    pub(crate) fn apply_initial_loaded_item_mods(
        session: &mut crate::session::WorldSession,
        loaded_equipped_item_guids: &[wow_core::ObjectGuid],
    ) -> wow_world_inventory::InitialLoadedItemModsOutcomeLikeCpp {
        wow_world_application::apply_initial_loaded_item_mods_like_cpp(
            session,
            loaded_equipped_item_guids,
        )
    }

    pub(crate) fn apply_loaded_equipped_enchants(
        session: &mut crate::session::WorldSession,
        item_guid: wow_core::ObjectGuid,
    ) -> wow_world_inventory::LoadedEquippedItemEnchantmentsOutcomeLikeCpp {
        wow_world_application::apply_loaded_equipped_item_enchantments_like_cpp(session, item_guid)
    }

    pub(crate) fn apply_item_bonus_action(
        session: &mut crate::session::WorldSession,
        action: wow_entities::ApplyEnchantmentEffectAction,
    ) -> bool {
        wow_world_application::apply_represented_item_bonus_action_state_like_cpp(session, action)
    }

    pub(crate) fn apply_aura_mask_no_update(
        session: &mut crate::session::WorldSession,
        spell_id: i32,
        caster_guid: wow_core::ObjectGuid,
        duration_ms: u32,
        aura_flags: u32,
        effect_mask: u32,
    ) -> Result<(), &'static str> {
        session
            .player_aura_application_cx_like_cpp()
            .apply_aura_with_effect_mask_provenance_and_update_like_cpp(
                spell_id,
                caster_guid,
                duration_ms,
                aura_flags,
                effect_mask,
                wow_entities::AuraCastProvenanceLikeCpp::default(),
                false,
            )
    }

    pub(crate) fn enchant_random_suffix_ref(
        session: &crate::session::WorldSession,
        random_properties_id: i32,
    ) -> Option<wow_entities::ApplyEnchantmentRandomSuffixRef> {
        session
            .catalogs
            .apply_enchantment_random_suffix_ref(random_properties_id)
    }

    pub(crate) fn enchant_effect_refs(
        session: &crate::session::WorldSession,
        enchantment_id: u32,
    ) -> Option<[wow_entities::ApplyEnchantmentEffectRef; 3]> {
        session
            .catalogs
            .apply_enchantment_effect_refs(enchantment_id)
    }
}
