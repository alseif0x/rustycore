// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scoped free helpers retired from remaining inline `src/session/**` files (Wave D1).

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use rand::SeedableRng;
use rand::rngs::StdRng;
use wow_constants::InventoryResult;
use wow_data::VehicleTemplateStoreLikeCpp;
use wow_entities::{
    InventoryStorageMovePlanLikeCpp, PlayerPersistentCapabilityStateLikeCpp, PlayerRestState,
};
use wow_handler::PacketUpdatePhase;
use wow_persistence::{
    PlayerCharacterCommittedGroupsLikeCpp, PlayerCharacterSaveRequestLikeCpp,
    PlayerTutorialsSaveLikeCpp,
};
use wow_world_application::{InventoryStorageMoveHostLikeCpp, InventoryStorageTargetLikeCpp};
use wow_world_core::session::RepresentedPlayerSkillStateLikeCpp;
use wow_world_core::session::mailbox::MapPhaseAdmissionLikeCpp;

use crate::session::{
    PlayerSaveOutcomeLikeCpp, PlayerSaveToDbSnapshotLikeCpp, RepresentedAlterAppearanceLikeCpp,
    SessionHandlerCatalogsLikeCpp, WorldSession,
};

// persistence/save
pub(crate) fn resolved_player_flags_for_rest_state_save(session: &WorldSession) -> Option<u32> {
    wow_world_quest::QuestRewardCx::resolved_player_flags_for_rest_state_save_from_access_like_cpp(
        &session
            .core
            .xp_gain_access_like_cpp(&session.catalogs, &session.config),
        &session.lifecycle,
        cfg!(test),
        &session.fixtures.progression.rest_mgr_test_fixture_like_cpp,
    )
}

pub(crate) fn represented_player_flags_for_rest_state_save_like_cpp(session: &WorldSession) -> u32 {
    resolved_player_flags_for_rest_state_save(session).unwrap_or_else(|| {
        session
            .lifecycle
            .represented_loaded_player_flags_for_test_like_cpp()
            .unwrap_or(0)
    })
}

pub(crate) async fn process_pending_periodic_player_save_like_cpp(session: &mut WorldSession) {
    crate::handlers::test_support::session_helpers::process_periodic_save(session).await;
}

pub(crate) fn fixture_mark_player_skills_saved_like_cpp(session: &mut WorldSession) {
    let Some(mut records) =
        crate::session::hub_ref(session).resolved_player_skill_records_like_cpp()
    else {
        return;
    };
    let Some(mut tombstones) =
        crate::session::hub_ref(session).resolved_player_skill_non_durable_tombstones_like_cpp()
    else {
        return;
    };
    for skill in records.values_mut() {
        if skill.state == RepresentedPlayerSkillStateLikeCpp::Deleted {
            tombstones.insert(skill.skill_id);
        }
        skill.state = RepresentedPlayerSkillStateLikeCpp::Unchanged;
    }
    let occupied = crate::session::hub_ref(session).complete_player_skill_occupied_slots_like_cpp();
    let _ = crate::handlers::test_support::session_shim_helpers_11::replace_player_skill_runtime_exact_like_cpp(
        session,
        records,
        true,
        occupied.is_some(),
        occupied,
        tombstones,
    );
    session.sync_player_registry_state_like_cpp();
}

// lifecycle/persistence/prepared
pub(crate) struct PreparedPlayerSave {
    pub request: PlayerCharacterSaveRequestLikeCpp,
    pub header: PlayerSaveToDbSnapshotLikeCpp,
    pub receipt: SavedPlayerReceipt,
}

pub(crate) enum SavedPlayerReceipt {
    Owner,
    Fixture {
        expected: PlayerCharacterCommittedGroupsLikeCpp,
        tutorials: Option<PlayerTutorialsSaveLikeCpp>,
    },
}

pub(crate) fn committed_groups_like_cpp(
    expected: &PlayerCharacterCommittedGroupsLikeCpp,
    committed: &PlayerCharacterCommittedGroupsLikeCpp,
) -> PlayerCharacterCommittedGroupsLikeCpp {
    PlayerCharacterCommittedGroupsLikeCpp {
        player_spells: expected.player_spells && committed.player_spells,
        fallback_player_spells: expected.fallback_player_spells && committed.fallback_player_spells,
        player_skills: expected.player_skills && committed.player_skills,
        equipment_sets: expected.equipment_sets && committed.equipment_sets,
        tutorials_changed: expected.tutorials_changed && committed.tutorials_changed,
        tutorials_insert: expected.tutorials_insert && committed.tutorials_insert,
        reputation: expected.reputation && committed.reputation,
        inventory_items: expected.inventory_items && committed.inventory_items,
        currencies: expected.currencies && committed.currencies,
        quest_statuses: expected.quest_statuses && committed.quest_statuses,
        trait_configs: expected.trait_configs && committed.trait_configs,
    }
}

pub(crate) fn prepare_player_save_like_cpp(
    session: &mut WorldSession,
    now: i64,
) -> Option<PreparedPlayerSave> {
    if session
        .lifecycle
        .durable_loot_money_persistence_tracker_like_cpp()
        .is_indeterminate_like_cpp()
    {
        return None;
    }
    if session.core.player_handle_like_cpp.is_none() {
        let header =
            crate::handlers::test_support::session_helpers::fixture_player_save_snapshot(session)?;
        let request =
            crate::handlers::test_support::session_save_fixture_helpers::current_player_character_save_request_like_cpp(
                session, &header, now,
            )?;
        return Some(PreparedPlayerSave {
            receipt: SavedPlayerReceipt::Fixture {
                expected: request.committed_groups_like_cpp(),
                tutorials: request.tutorials.clone(),
            },
            request,
            header,
        });
    }
    let talent_store = session.catalogs.talent_store().map(AsRef::as_ref);
    let spell_store = session
        .catalogs
        .spell_catalogs
        .spell_store()
        .map(AsRef::as_ref);
    let chr_races_store = session.catalogs.chr.races_store.as_deref();
    let difficulty_store = session.catalogs.difficulty_store.as_deref();
    let item_effect_store = session.catalogs.items.effect_store.as_deref();
    let enchantment_store = session
        .catalogs
        .spell_catalogs
        .spell_item_enchantment_store
        .as_deref();
    let currency_types_store = session.catalogs.currency_types_store.as_deref();
    let quest_store = session.catalogs.quests.store.as_deref();
    let owner = session.core.player_save_operation_access_like_cpp(
        talent_store,
        spell_store,
        chr_races_store,
        difficulty_store,
        item_effect_store,
        enchantment_store,
        currency_types_store,
        quest_store,
        session.config.quest_status_keep_abandoned_like_cpp,
    );
    let inputs = session.lifecycle.player_save_session_inputs_like_cpp(now);
    let captured = owner.capture_like_cpp(inputs)?;
    let (request, header, _receipt) = captured.into_parts_like_cpp();
    Some(PreparedPlayerSave {
        request,
        header,
        receipt: SavedPlayerReceipt::Owner,
    })
}

pub(crate) fn player_save_snapshot_blocked_for_test(session: &mut WorldSession, now: i64) -> bool {
    prepare_player_save_like_cpp(session, now).is_none()
}

// persistence/plans
pub(crate) fn mutate_player_persistent_capability_state_like_cpp<R>(
    session: &mut WorldSession,
    mutate: impl FnOnce(&mut PlayerPersistentCapabilityStateLikeCpp) -> R,
) -> Option<R> {
    let mut state = wow_world_spell::player_persistent_capability_state_snapshot_like_cpp(session)?;
    let result = mutate(&mut state);
    session
        .lifecycle
        .set_represented_at_login_flags_for_test_like_cpp(state.at_login_flags);
    session
        .fixtures
        .progression
        .represented_weapon_proficiency_like_cpp = state.weapon_proficiency;
    session
        .fixtures
        .progression
        .represented_armor_proficiency_like_cpp = state.armor_proficiency;
    Some(result)
}

// canonical_access/operations
pub(crate) fn mutate_player_rest_state_like_cpp<R>(
    session: &mut WorldSession,
    f: impl FnOnce(&mut PlayerRestState) -> R,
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

// catalogs/operations
pub(crate) fn set_rested_xp_config_like_cpp(
    session: &mut WorldSession,
    max_player_level_config: u32,
    rest_offline_wilderness_rate: f32,
    rest_offline_tavern_or_city_rate: f32,
    rest_ingame_rate: f32,
) {
    session.config.max_player_level_config_like_cpp = max_player_level_config;
    session
        .fixtures
        .progression
        .rest_mgr_test_fixture_like_cpp
        .rest_offline_wilderness_rate_like_cpp = rest_offline_wilderness_rate;
    session
        .fixtures
        .progression
        .rest_mgr_test_fixture_like_cpp
        .rest_offline_tavern_or_city_rate_like_cpp = rest_offline_tavern_or_city_rate;
    session
        .fixtures
        .progression
        .rest_mgr_test_fixture_like_cpp
        .rest_ingame_rate_like_cpp = rest_ingame_rate;
}

// connection
pub(crate) async fn poll_instance_link(session: &mut WorldSession) {
    let generators = crate::handlers::test_support::session_shim_helpers_12::id_gens(session);
    let player_bootstrap =
        crate::handlers::test_support::session_shim_helpers_12::player_bootstrap_catalogs_for_test_like_cpp(
            session,
        );
    let creature_spawn_catalogs =
        crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session);
    let player_rest_rates =
        crate::handlers::test_support::session_shim_helpers_12::player_rest_rate_policy_for_test_like_cpp(
            session,
        );
    let progression =
        crate::handlers::test_support::session_shim_helpers_12::progression_catalogs_for_test_like_cpp(
            session,
        );
    let feature_policy =
        crate::handlers::test_support::session_shim_helpers_12::support_feature_policy_for_test_like_cpp(
            session,
        );
    crate::session::poll_instance_link_for_test(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        &player_bootstrap,
        &player_rest_rates,
        &progression,
        &feature_policy,
        &SessionHandlerCatalogsLikeCpp::default().player_grid_loader,
    )
    .await;
}

// connection_identity
pub(crate) fn seed_empty_seasonal_event_bucket_like_cpp(session: &mut WorldSession, event_id: u16) {
    let _ =
        crate::handlers::test_support::session_helpers::mutate_quest_gameplay(session, |state| {
            state.ensure_seasonal_event_like_cpp(event_id)
        });
}

// construction
pub(crate) fn seed_represented_runtime_rng_like_cpp(session: &mut WorldSession, seed: u64) {
    session.core.driver.represented_runtime_rng_like_cpp = StdRng::seed_from_u64(seed);
}

// driver/phase_consumer
pub(crate) fn current_map_phase_admission_for_test_like_cpp(
    session: &WorldSession,
    coordinator_id: u64,
    tick_epoch: u64,
    diff_ms: u32,
) -> Option<MapPhaseAdmissionLikeCpp> {
    let guid = session.player_guid()?;
    let registration = session
        .player_registry()?
        .session_phase_address_like_cpp(guid)?
        .registration();
    let handle = session.core.player_handle_like_cpp?;
    let manager = session.core.canonical_map_manager.as_ref()?;
    let manager = manager.lock().ok()?;
    let (map_key, residence_revision) =
        manager.player_active_residence_revision_like_cpp(handle)?;
    Some(MapPhaseAdmissionLikeCpp {
        coordinator_id,
        tick_epoch,
        phase: PacketUpdatePhase::Map,
        registration,
        handle,
        map_key,
        map_incarnation: manager.map_incarnation_like_cpp(map_key)?,
        residence_revision,
        diff_ms,
    })
}

// lifecycle/persistence
pub(crate) async fn save_current_player_to_db_like_cpp(
    session: &mut WorldSession,
) -> PlayerSaveOutcomeLikeCpp {
    let generators = crate::handlers::test_support::session_shim_helpers_12::id_gens(session);
    wow_world_lifecycle::save_current_player_to_db_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
    )
    .await
}

// player_binding
pub(crate) fn set_player_class_like_cpp(session: &mut WorldSession, class: u8) {
    if crate::session::hub_ref(session).player_class_like_cpp() != class {
        session
            .core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    }
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.unit_mut().set_class(class);
            player.unit_mut().set_player_class(class);
        })
        .is_some();
    if !canonical {
        session
            .core
            .player_identity_bootstrap_like_cpp
            .get_or_insert_default()
            .class = class;
        session.fixtures.identity.player_class = class;
    }
    wow_world_quest::refresh_represented_talent_points_like_cpp(session);
}

// player_cast/state
pub(crate) async fn tick_pending_spell_cast_request_like_cpp(session: &mut WorldSession) {
    let generators = crate::handlers::test_support::session_shim_helpers_12::id_gens(session);
    let creature_spawn_catalogs =
        crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session);
    session
        .tick_pending_spell_cast_request_with_generator_like_cpp(
            generators.item.as_ref(),
            &creature_spawn_catalogs,
        )
        .await;
}

// player_items/appearance
pub(crate) fn represented_alter_appearance_requests_like_cpp(
    session: &WorldSession,
) -> &[RepresentedAlterAppearanceLikeCpp] {
    &session
        .fixtures
        .presentation
        .represented_alter_appearance_requests_like_cpp
}

// player_items/catalog
pub(crate) fn set_loot_item_store_test_seam_like_cpp(
    session: &mut WorldSession,
    grants: Arc<AtomicUsize>,
    success: bool,
) {
    session
        .loot
        .set_loot_item_store_test_seam_like_cpp(grants, success);
}

// player_items/persistence
pub(crate) fn set_loot_item_store_test_commit_gate_like_cpp(
    session: &mut WorldSession,
    gate: Arc<tokio::sync::Notify>,
) {
    session
        .loot
        .set_loot_item_store_test_commit_gate_like_cpp(gate);
}

// player_items/storage_move_host
pub(crate) fn plan_inventory_storage_move_like_cpp(
    session: &WorldSession,
    source_bag: u8,
    source_slot: u8,
    destination_bag: u8,
    destination_slot: u8,
    target: InventoryStorageTargetLikeCpp,
) -> Option<Result<InventoryStorageMovePlanLikeCpp, InventoryResult>> {
    <WorldSession as InventoryStorageMoveHostLikeCpp>::storage_move_plan_like_cpp(
        session,
        source_bag,
        source_slot,
        destination_bag,
        destination_slot,
        target,
    )
}

// taxi/operations
pub(crate) fn set_vehicle_template_store(
    session: &mut WorldSession,
    store: Arc<VehicleTemplateStoreLikeCpp>,
) {
    session.catalogs.vehicle_template_store = Some(store);
}

// driver/mod
pub(crate) fn session_handler_catalogs_for_test_like_cpp(
    session: &WorldSession,
) -> SessionHandlerCatalogsLikeCpp {
    let empty_catalogs = SessionHandlerCatalogsLikeCpp::default();
    let catalogs = session
        .catalogs
        .object_mgr_catalogs_like_cpp
        .as_ref()
        .cloned()
        .unwrap_or_default();
    SessionHandlerCatalogsLikeCpp {
        object_mgr: catalogs,
        area_triggers: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::area_trigger_catalogs_for_test_like_cpp(
                session,
            ),
        ),
        player_grid_loader: empty_catalogs.player_grid_loader,
        item_valuation: Arc::new(session.catalogs.item_valuation_catalogs_for_test_like_cpp()),
        player_bootstrap: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::player_bootstrap_catalogs_for_test_like_cpp(
                session,
            ),
        ),
        player_rest_rates: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::player_rest_rate_policy_for_test_like_cpp(
                session,
            ),
        ),
        creature_spawns: Arc::new(
            crate::handlers::test_support::session_helpers::creature_spawn_catalogs(session),
        ),
        progression: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::progression_catalogs_for_test_like_cpp(
                session,
            ),
        ),
        battle_pet_trainer_selection: session
            .fixtures
            .pets
            .battle_pet_selection_store_like_cpp()
            .cloned()
            .unwrap_or(empty_catalogs.battle_pet_trainer_selection),
        chat_policy: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::chat_policy_catalogs_for_test_like_cpp(
                session,
            ),
        ),
        group_invite_policy: Arc::new(session.config.group_invite_policy_for_test_like_cpp()),
        trade_policy: empty_catalogs.trade_policy,
        support_feature_policy: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::support_feature_policy_for_test_like_cpp(
                session,
            ),
        ),
        player_regeneration_rates: empty_catalogs.player_regeneration_rates,
        bank_bag_slot_prices: session
            .catalogs
            .bank_bag_slot_prices_store
            .clone()
            .unwrap_or(empty_catalogs.bank_bag_slot_prices),
        adventure_map_pois: session
            .catalogs
            .adventure_map_poi_store
            .clone()
            .unwrap_or(empty_catalogs.adventure_map_pois),
        quest_info: session
            .catalogs
            .quests
            .info_store
            .clone()
            .unwrap_or(empty_catalogs.quest_info),
        battlemaster_lists: session
            .catalogs
            .battlemaster_list_store
            .clone()
            .unwrap_or(empty_catalogs.battlemaster_lists),
        emotes: session
            .catalogs
            .emotes_store
            .clone()
            .unwrap_or(empty_catalogs.emotes),
        emotes_text: session
            .catalogs
            .emotes_text_store
            .clone()
            .unwrap_or(empty_catalogs.emotes_text),
        graveyards: session
            .catalogs
            .graveyard_store
            .clone()
            .unwrap_or(empty_catalogs.graveyards),
        lfg_dungeons: session
            .catalogs
            .lfg_dungeon_store_like_cpp
            .clone()
            .unwrap_or(empty_catalogs.lfg_dungeons),
        tact_keys: session
            .catalogs
            .tact_key_store
            .clone()
            .unwrap_or(empty_catalogs.tact_keys),
        hotfixes: empty_catalogs.hotfixes,
        modules: Arc::clone(session.module_hooks.registry_like_cpp()),
        id_generators: Arc::new(
            crate::handlers::test_support::session_shim_helpers_12::id_gens(session),
        ),
    }
}

pub(crate) use current_map_phase_admission_for_test_like_cpp as map_phase_adm;
pub(crate) use prepare_player_save_like_cpp as prep_save;
pub(crate) use save_current_player_to_db_like_cpp as save_player;
pub(crate) use session_handler_catalogs_for_test_like_cpp as handler_catalogs;
pub(crate) use set_loot_item_store_test_seam_like_cpp as set_loot_seam;
pub(crate) use tick_pending_spell_cast_request_like_cpp as tick_cast;

pub(crate) async fn update(session: &mut WorldSession, diff_ms: u32) -> usize {
    let catalogs = handler_catalogs(session);
    session
        .update_with_catalogs_like_cpp(diff_ms, &catalogs)
        .await
}

pub(crate) async fn process_pending(session: &mut WorldSession) {
    let catalogs = handler_catalogs(session);
    session
        .process_pending_with_catalogs_like_cpp(&catalogs)
        .await;
}

pub(crate) async fn pump_cmds(session: &mut WorldSession) {
    let catalogs = handler_catalogs(session);
    session
        .process_represented_session_commands_with_catalogs_like_cpp(&catalogs)
        .await;
}
