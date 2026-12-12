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

pub(crate) mod entries;
pub(crate) mod packets;
pub(crate) mod world;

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
pub(crate) use wow_data::progression_rewards::{FactionEntry, FactionStore};
pub(crate) use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestStore, QuestTemplate,
};
pub(crate) use wow_data::reputation::{ReputationFlagsLikeCpp, ReputationRankLikeCpp};
pub(crate) use wow_data::{
    DifficultyStore, GraveyardStore, ItemRecord, ItemSearchNameEntry, ItemSearchNameStore,
    ItemSparseTemplateEntry, ItemStatsStore, ItemStore, MapDifficultyEntry, MapDifficultyStore,
    MapEntry, MapStore, SpellStore,
};
pub(crate) use wow_packet::ServerPacket;
pub(crate) use wow_packet::WorldPacket;
pub(crate) use wow_packet::packets::misc::TRADE_STATUS_INITIATED_LIKE_CPP;
pub(crate) use wow_packet::packets::misc::compress_account_data_like_cpp;
pub(crate) use wow_packet::packets::misc::{
    SUPPORT_SPAM_TYPE_CHAT_LIKE_CPP, empty_battle_pet_guid_like_cpp,
};
pub(crate) use wow_packet::packets::misc::{
    TRADE_STATUS_ACCEPTED_LIKE_CPP, TRADE_STATUS_STATE_CHANGED_LIKE_CPP,
    TRADE_STATUS_UNACCEPTED_LIKE_CPP,
};
pub(crate) use wow_social::group::{
    DIFFICULTY_NORMAL_LIKE_CPP, GROUP_FLAG_LFG_LIKE_CPP, GroupInfo, GroupRegistry, PendingInvites,
};

pub(crate) use wow_handler::{PacketProcessing, SessionStatus};
pub(crate) use wow_packet::packets::chat::{
    JoinChannel, MAX_CHANNEL_NAME_STR_LIKE_CPP, MAX_CHANNEL_PASS_STR_LIKE_CPP,
};

pub(crate) use entries::*;
pub(crate) use packets::*;
pub(crate) use world::*;

pub(crate) use session_helpers::*;

pub(crate) mod session_helpers {
    pub(crate) async fn handle_area_trigger_for_test(
        session: &mut crate::session::WorldSession,
        pkt: wow_packet::WorldPacket,
    ) {
        let catalogs = session.area_trigger_catalogs_for_test_like_cpp();
        let gens = session.id_generators_for_test_like_cpp();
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
        let generators = session.id_generators_for_test_like_cpp();
        let creature_spawn_catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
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
        session
            .mutate_cast_execution_like_cpp(|state| state.active = cast)
            .is_some()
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
        session.mutate_cast_execution_like_cpp(|s| {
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
        let catalogs = session
            .world_query_catalogs_like_cpp()
            .cloned()
            .unwrap_or_default();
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
        let generators = session.id_generators_for_test_like_cpp();
        let selection = session
            .battle_pet_selection_store_like_cpp()
            .cloned()
            .unwrap_or_else(|| {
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
        let generators = session.id_generators_for_test_like_cpp();
        let creature_spawns = session.creature_spawn_catalogs_for_test_like_cpp();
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
}
