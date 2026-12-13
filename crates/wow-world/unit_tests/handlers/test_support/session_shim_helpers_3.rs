// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::sync::Arc;

use wow_constants::unit::{UnitPvpFlags, UnitStandStateType};
use wow_core::{ObjectGuid, VoidStorageItemIdGeneratorLikeCpp};
use wow_data::{
    BankBagSlotPricesStore, BattlemasterListStore, CinematicSequencesStore,
    ExplorationBaseXpStoreLikeCpp, ImportPriceStores, PetDefaultSpellStoreLikeCpp,
    PetFamilySpellStoreLikeCpp, PetLevelupSpellStoreLikeCpp,
};
use wow_entities::{
    PhaseShift, PlayerGameplayState, PlayerItemTimeUpdate, PlayerPetLifecycleStateLikeCpp,
};
use wow_map::MapKey;
use wow_persistence::{
    ItemTemplateAddonCatalogPersistencePortLikeCpp, StoredItemMoneyPersistencePortLikeCpp,
};
use wow_world_core::session::{
    CoreXPGainFixtureRefsLikeCpp, ObjectMgrCatalogsLikeCpp, RepresentedLiveApplicationLikeCpp,
    StatsAuraFixtureRefs, StatsCombatFixtureRefs, StatsFixtureRefs, UnitMoveTypeLikeCpp,
};
use wow_world_inventory::{
    RepresentedBankItemMoveLikeCpp, RepresentedGuildRepairBankStateLikeCpp,
    RepresentedGuildRepairBankWithdrawLikeCpp,
};

use crate::session::{DurableItemLootPersistenceGuardLikeCpp, WorldSession};

// stand_state_adapter
pub(crate) fn rep_live_applications(
    session: &WorldSession,
) -> &[RepresentedLiveApplicationLikeCpp] {
    session
        .fixtures
        .presentation
        .represented_live_applications_like_cpp()
}

pub(crate) fn player_stand_state(session: &WorldSession) -> UnitStandStateType {
    crate::session::hub_ref(session).player_stand_state_like_cpp()
}

pub(crate) fn set_player_stand_state(session: &mut WorldSession, state: UnitStandStateType) {
    crate::session::hub_mut(session).set_player_stand_state_like_cpp(state)
}

// combat/state
pub(crate) fn canonical_player_pvp_flags(
    session: &WorldSession,
    guid: ObjectGuid,
) -> Option<UnitPvpFlags> {
    crate::session::hub_ref(session).canonical_player_pvp_flags_like_cpp(guid)
}

pub(crate) fn set_player_pvp_state(
    session: &mut WorldSession,
    hostile: bool,
    pvp_enabled: bool,
    in_pvp_flag: bool,
) {
    crate::session::hub_mut(session).set_player_pvp_state_like_cpp(
        hostile,
        pvp_enabled,
        in_pvp_flag,
    )
}

pub(crate) fn combat_rating_multiplier(session: &WorldSession, level: u8, rating: u32) -> f32 {
    session
        .catalogs
        .combat_rating_multiplier_like_cpp(level, rating)
}

pub(crate) fn player_has_in_pvp_flag(session: &WorldSession, guid: ObjectGuid) -> Option<bool> {
    crate::session::hub_ref(session).player_has_in_pvp_flag_like_cpp(guid)
}

pub(crate) fn begin_canonical_player_combat_ref(
    session: &mut WorldSession,
    attacker_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    relation_represented: bool,
    attacker_is_friendly_to_victim: bool,
    victim_is_friendly_to_attacker: bool,
) -> bool {
    crate::session::hub_mut(session).begin_canonical_player_combat_ref_like_cpp(
        attacker_guid,
        victim_guid,
        relation_represented,
        attacker_is_friendly_to_victim,
        victim_is_friendly_to_attacker,
    )
}

// world_entities/gameobject_overrides
pub(crate) fn record_go_zone_area(
    session: &mut WorldSession,
    guid: ObjectGuid,
    zone_id: u32,
    area_id: u32,
) {
    session
        .world_entities
        .record_represented_gameobject_zone_area_like_cpp(guid, zone_id, area_id)
}

pub(crate) fn record_go_spell_id(session: &mut WorldSession, guid: ObjectGuid, spell_id: u32) {
    let (state, mut hub) = crate::session::split_world_entities_mut(session);
    state.record_represented_gameobject_spell_id_like_cpp(&mut hub, guid, spell_id)
}

pub(crate) fn record_go_phase_shift(
    session: &mut WorldSession,
    guid: ObjectGuid,
    phase_shift: PhaseShift,
) {
    session
        .world_entities
        .record_represented_gameobject_phase_shift_like_cpp(guid, phase_shift)
}

pub(crate) fn record_go_anim_progress(
    session: &mut WorldSession,
    guid: ObjectGuid,
    anim_progress: u8,
) {
    session
        .world_entities
        .record_represented_gameobject_anim_progress_like_cpp(guid, anim_progress)
}

pub(crate) fn record_go_display_model(
    session: &mut WorldSession,
    guid: ObjectGuid,
    display_id: u32,
    scale: f32,
    rotation: [f32; 4],
) {
    session
        .world_entities
        .record_represented_gameobject_display_model_like_cpp(guid, display_id, scale, rotation)
}

pub(crate) fn record_go_override(
    session: &mut WorldSession,
    guid: ObjectGuid,
    flags: u32,
    faction_template: u32,
    override_source_known: bool,
) {
    session
        .world_entities
        .record_represented_gameobject_override_like_cpp(
            guid,
            flags,
            faction_template,
            override_source_known,
        )
}

// character_customization
pub(crate) fn rep_learn_title(session: &mut WorldSession, title_id: u32) {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| player.learn_title_like_cpp(title_id))
        .is_some();
    if !canonical && session.core.player_handle_like_cpp.is_none() {
        session
            .quest_state
            .fixture_set_represented_known_title_like_cpp(title_id, true);
    }
}

pub(crate) fn rep_has_title(session: &WorldSession, title_id: u32) -> bool {
    let canonical = session
        .core
        .with_owned_player_like_cpp(|player| player.has_title_like_cpp(title_id));
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return session
            .quest_state
            .fixture_has_represented_known_title_like_cpp(title_id);
    }
    canonical.unwrap_or(false)
}

pub(crate) fn rep_set_chosen_title(session: &mut WorldSession, title_id: i32) {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| player.set_chosen_title_like_cpp(title_id))
        .is_some();
    if !canonical && session.core.player_handle_like_cpp.is_none() {
        session
            .quest_state
            .fixture_set_represented_chosen_title_like_cpp(title_id);
    }
}

// catalogs/operations
pub(crate) fn set_import_price_stores(session: &mut WorldSession, stores: Arc<ImportPriceStores>) {
    session.catalogs.set_import_price_stores(stores)
}

pub(crate) fn set_battlemaster_list_store(
    session: &mut WorldSession,
    store: Arc<BattlemasterListStore>,
) {
    session.catalogs.set_battlemaster_list_store(store)
}

pub(crate) fn set_pet_levelup_spell_store(
    session: &mut WorldSession,
    store: Arc<PetLevelupSpellStoreLikeCpp>,
) {
    session.catalogs.set_pet_levelup_spell_store(store)
}

pub(crate) fn set_pet_default_spell_store(
    session: &mut WorldSession,
    store: Arc<PetDefaultSpellStoreLikeCpp>,
) {
    session.catalogs.set_pet_default_spell_store(store)
}

pub(crate) fn set_pet_family_spell_store(
    session: &mut WorldSession,
    store: Arc<PetFamilySpellStoreLikeCpp>,
) {
    session.catalogs.set_pet_family_spell_store(store)
}

pub(crate) fn set_object_mgr_catalogs(
    session: &mut WorldSession,
    catalogs: Arc<ObjectMgrCatalogsLikeCpp>,
) {
    session.catalogs.set_object_mgr_catalogs_like_cpp(catalogs)
}

pub(crate) fn set_exploration_base_xp_store(
    session: &mut WorldSession,
    store: Arc<ExplorationBaseXpStoreLikeCpp>,
) {
    session
        .catalogs
        .set_exploration_base_xp_store_like_cpp(store)
}

pub(crate) fn world_query_catalogs(session: &WorldSession) -> Option<&ObjectMgrCatalogsLikeCpp> {
    session.catalogs.world_query_catalogs_like_cpp()
}

pub(crate) fn set_cinematic_sequences_store(
    session: &mut WorldSession,
    store: Arc<CinematicSequencesStore>,
) {
    session.catalogs.set_cinematic_sequences_store(store)
}

// support_features
pub(crate) fn rep_support_enabled(session: &WorldSession) -> bool {
    session.interaction.represented_support_enabled_like_cpp()
}

pub(crate) fn set_rep_support_enabled(session: &mut WorldSession, enabled: bool) {
    session
        .interaction
        .set_represented_support_enabled_like_cpp(enabled)
}

pub(crate) fn rep_support_bugs_enabled(session: &WorldSession) -> bool {
    session
        .interaction
        .represented_support_bugs_enabled_like_cpp()
}

pub(crate) fn set_rep_support_bugs_enabled(session: &mut WorldSession, enabled: bool) {
    session
        .interaction
        .set_represented_support_bugs_enabled_like_cpp(enabled)
}

pub(crate) fn rep_bug_system_status(session: &WorldSession) -> bool {
    session.interaction.represented_bug_system_status_like_cpp()
}

pub(crate) fn rep_support_complaints_enabled(session: &WorldSession) -> bool {
    session
        .interaction
        .represented_support_complaints_enabled_like_cpp()
}

pub(crate) fn set_rep_support_complaints_enabled(session: &mut WorldSession, enabled: bool) {
    session
        .interaction
        .set_represented_support_complaints_enabled_like_cpp(enabled)
}

pub(crate) fn rep_complaint_system_status(session: &WorldSession) -> bool {
    session
        .interaction
        .represented_complaint_system_status_like_cpp()
}

pub(crate) fn rep_support_suggestions_enabled(session: &WorldSession) -> bool {
    session
        .interaction
        .represented_support_suggestions_enabled_like_cpp()
}

pub(crate) fn set_rep_support_suggestions_enabled(session: &mut WorldSession, enabled: bool) {
    session
        .interaction
        .set_represented_support_suggestions_enabled_like_cpp(enabled)
}

pub(crate) fn rep_suggestion_system_status(session: &WorldSession) -> bool {
    session
        .interaction
        .represented_suggestion_system_status_like_cpp()
}

// pets/battle_pet_slots
pub(crate) fn bpet_set_battle_slot(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    slot: u8,
) -> bool {
    crate::session::hub_mut(session).battle_pet_set_battle_slot_like_cpp(pet_guid, slot)
}

pub(crate) fn bpet_unlock_slot(session: &mut WorldSession, slot: u8) -> bool {
    crate::session::hub_mut(session).battle_pet_unlock_slot_like_cpp(slot)
}

pub(crate) fn complete_bpet_slot_load(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = (u8, Option<ObjectGuid>, bool)>,
) -> bool {
    crate::session::hub_mut(session)
        .complete_represented_battle_pet_slot_authority_load_like_cpp(rows)
}

pub(crate) fn rep_bpet_slot(session: &WorldSession, slot: u8) -> Option<ObjectGuid> {
    session
        .fixtures
        .pets
        .represented_battle_pet_slot_like_cpp(slot)
}

pub(crate) fn rep_bpet_slot_locked(session: &WorldSession, slot: u8) -> Option<bool> {
    session
        .fixtures
        .pets
        .represented_battle_pet_slot_locked_like_cpp(slot)
}

// player_items/persistence
pub(crate) fn begin_durable_item_loot_persistence(
    session: &WorldSession,
) -> DurableItemLootPersistenceGuardLikeCpp {
    crate::session::cx_inventory_ref(session).begin_durable_item_loot_persistence_like_cpp()
}

pub(crate) fn set_stored_item_money_port(
    session: &mut WorldSession,
    port: Arc<dyn StoredItemMoneyPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_stored_item_money_persistence_port_like_cpp(port)
}

pub(crate) fn set_item_template_addon_port(
    session: &mut WorldSession,
    port: Arc<dyn ItemTemplateAddonCatalogPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_item_template_addon_catalog_persistence_port_like_cpp(port)
}

pub(crate) fn send_item_time_update_plan(session: &WorldSession, update: &PlayerItemTimeUpdate) {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.send_item_time_update_plan(hub, update)
}

// action_bar_adapter
pub(crate) fn active_player_update_state(session: &WorldSession) -> Option<(u32, i32, u8)> {
    crate::session::hub_ref(session).active_player_update_state_like_cpp()
}

pub(crate) fn active_player_local_flags(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).active_player_local_flags_like_cpp()
}

pub(crate) fn rep_action_button(session: &WorldSession, index: u8) -> Option<u32> {
    crate::session::hub_ref(session).represented_action_button_like_cpp(index)
}

pub(crate) fn mutate_active_player_update_state<R>(
    session: &mut WorldSession,
    mutate: impl FnOnce(&mut PlayerGameplayState) -> R,
) -> Option<R> {
    crate::session::hub_mut(session).mutate_active_player_update_state_like_cpp(mutate)
}

pub(crate) fn apply_tutorial_action(
    session: &mut WorldSession,
    action: u8,
    tutorial_bit: Option<u32>,
) -> bool {
    match action {
        wow_packet::packets::misc::TUTORIAL_ACTION_UPDATE_LIKE_CPP => {
            let Some(tutorial_bit) = tutorial_bit else {
                return false;
            };
            let index = (tutorial_bit >> 5) as usize;
            if index >= session.lifecycle.tutorial_values_like_cpp().len() {
                return false;
            }
            let flag = session.lifecycle.tutorial_values_like_cpp()[index]
                | (1u32 << (tutorial_bit & 0x1F));
            session.lifecycle.set_tutorial_int_like_cpp(index, flag)
        }
        wow_packet::packets::misc::TUTORIAL_ACTION_CLEAR_LIKE_CPP => {
            for index in 0..session.lifecycle.tutorial_values_like_cpp().len() {
                session.lifecycle.set_tutorial_int_like_cpp(index, u32::MAX);
            }
            true
        }
        wow_packet::packets::misc::TUTORIAL_ACTION_RESET_LIKE_CPP => {
            for index in 0..session.lifecycle.tutorial_values_like_cpp().len() {
                session.lifecycle.set_tutorial_int_like_cpp(index, 0);
            }
            true
        }
        _ => false,
    }
}

// instances/difficulty
pub(crate) fn rep_dungeon_difficulty_id(session: &WorldSession) -> u32 {
    let (state, hub) = crate::session::split_instances_ref(session);
    state.represented_dungeon_difficulty_id_like_cpp(hub)
}

pub(crate) fn set_rep_dungeon_difficulty_id(session: &mut WorldSession, difficulty_id: u32) {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.set_represented_dungeon_difficulty_id_for_test_like_cpp(&mut hub, difficulty_id)
}

pub(crate) fn current_player_map_difficulty_id(session: &WorldSession) -> Option<u8> {
    session
        .core
        .current_canonical_player_map_difficulty_id_like_cpp()
}

pub(crate) fn player_difficulty_prefs_snapshot(session: &WorldSession) -> Option<(u32, u32, u32)> {
    let (state, hub) = crate::session::split_instances_ref(session);
    state.player_difficulty_preferences_snapshot_like_cpp(hub)
}

pub(crate) fn resolved_dungeon_difficulty_id(session: &WorldSession) -> Option<u32> {
    let (state, hub) = crate::session::split_instances_ref(session);
    state.resolved_dungeon_difficulty_id_like_cpp(hub)
}

pub(crate) fn rep_raid_difficulty_id(session: &WorldSession) -> u32 {
    player_difficulty_prefs_snapshot(session)
        .map(|preferences| preferences.1)
        .expect("test Player raid difficulty owner must resolve")
}

pub(crate) fn rep_legacy_raid_difficulty_id(session: &WorldSession) -> u32 {
    player_difficulty_prefs_snapshot(session)
        .map(|preferences| preferences.2)
        .expect("test Player legacy raid difficulty owner must resolve")
}

// instances/map_resolution
pub(crate) fn current_player_map_key(session: &WorldSession) -> Option<MapKey> {
    session.core.current_canonical_player_map_key_like_cpp()
}

// connection_identity
pub(crate) fn session_auto_reply_msg(session: &WorldSession) -> Option<String> {
    session.core.auto_reply_msg_like_cpp()
}

pub(crate) fn set_void_storage_id_gen(
    session: &mut WorldSession,
    generator: Arc<VoidStorageItemIdGeneratorLikeCpp>,
) {
    session
        .core
        .set_void_storage_item_id_generator_like_cpp(generator)
}

pub(crate) fn set_session_realm_id(session: &mut WorldSession, realm_id: u16) {
    session.core.set_realm_id(realm_id)
}

pub(crate) fn session_is_legit_character(session: &WorldSession, guid: &ObjectGuid) -> bool {
    session.core.is_legit_character(guid)
}

// pets/pet
pub(crate) fn rep_pet_guid(session: &WorldSession) -> Option<ObjectGuid> {
    crate::session::hub_ref(session).represented_pet_guid_like_cpp()
}

pub(crate) fn rep_pet_move_speed_rate(
    session: &WorldSession,
    move_type: UnitMoveTypeLikeCpp,
) -> f32 {
    crate::session::hub_ref(session).represented_pet_movement_speed_rate_like_cpp(move_type)
}

pub(crate) fn rep_pet_speed_propagations(session: &WorldSession) -> u32 {
    session
        .fixtures
        .pets
        .represented_pet_speed_propagations_like_cpp()
}

pub(crate) fn player_pet_lifecycle_snapshot(
    session: &WorldSession,
) -> Option<PlayerPetLifecycleStateLikeCpp> {
    crate::session::hub_ref(session).player_pet_lifecycle_state_snapshot_like_cpp()
}

pub(crate) fn update_player_pet_lifecycle(
    session: &mut WorldSession,
    update: impl FnOnce(&mut PlayerPetLifecycleStateLikeCpp),
) -> bool {
    crate::session::hub_mut(session).update_player_pet_lifecycle_state_like_cpp(update)
}

// xp_grants
pub(crate) fn give_xp_runtime(
    session: &mut WorldSession,
    xp: u32,
    victim: ObjectGuid,
    group_rate: f32,
) -> bool {
    let wow_world_core::session::state::SessionFixtures {
        identity,
        progression,
        combat,
        movement,
        auras,
        battleground,
        ..
    } = &mut session.fixtures;

    let core_fixtures = CoreXPGainFixtureRefsLikeCpp::new_like_cpp(
        &mut progression.player_xp,
        &mut progression.player_next_level_xp,
        &movement.player_position,
        &battleground.player_battleground_type_id_like_cpp,
        &battleground.player_battleground_map_id_like_cpp,
        &battleground.represented_battleground_status_like_cpp,
        &battleground.represented_battleground_queue_slots_like_cpp,
        &battleground.represented_arena_team_id_invited_like_cpp,
        &mut progression.rest_mgr_test_fixture_like_cpp,
        &auras.player_aura_authority_complete_like_cpp,
        &auras.player_spell_hit_aura_authority_tombstoned_like_cpp,
        &auras.visible_auras,
        &auras.canonical_threat_aura_snapshots_like_cpp,
    );
    let stats_fixtures = StatsFixtureRefs::new_like_cpp(
        StatsCombatFixtureRefs::new_like_cpp(
            &mut combat.player_health_like_cpp,
            &mut combat.player_max_health_like_cpp,
            &mut combat.player_alive_like_cpp,
            &mut combat.represented_player_powers_like_cpp[0],
            &mut combat.represented_player_max_powers_like_cpp[0],
            &mut combat.represented_player_base_mana_like_cpp,
        ),
        StatsAuraFixtureRefs::new_like_cpp(
            &auras.represented_shapeshift_form_like_cpp,
            &auras.player_aura_authority_complete_like_cpp,
            &auras.player_spell_hit_aura_authority_tombstoned_like_cpp,
            &auras.visible_auras,
            &auras.canonical_threat_aura_snapshots_like_cpp,
        ),
    );
    let mut fixtures = wow_world_quest::QuestXpGainFixtureRefsLikeCpp::new_like_cpp(
        core_fixtures,
        &mut progression.player_character_points_like_cpp,
        &progression.represented_gray_level_script_overrides_like_cpp,
        &progression.represented_talents_like_cpp,
        &progression.represented_active_talent_group_like_cpp,
        stats_fixtures,
    );

    let player = session
        .core
        .quest_reward_player_access_like_cpp(&identity.player_race, &identity.player_class);
    let mut operation = wow_world_quest::QuestRewardCx::new(
        &mut session.inventory,
        &mut session.lifecycle,
        &mut session.quest_state,
        player,
        &mut identity.player_level,
        &session.catalogs,
        &session.config,
        &session.social,
        session.catalogs.currency_types_store.as_deref(),
        session.catalogs.quests.xp_store.as_deref(),
        cfg!(test),
        &session.module_hooks,
    );
    operation.give_xp_runtime_like_cpp(xp, victim, group_rate, &mut fixtures)
}

// player_items/bank
pub(crate) fn set_bank_bag_slot_prices_store(
    session: &mut WorldSession,
    store: Arc<BankBagSlotPricesStore>,
) {
    session.catalogs.set_bank_bag_slot_prices_store(store)
}

pub(crate) fn rep_bank_item_moves(session: &WorldSession) -> &[RepresentedBankItemMoveLikeCpp] {
    session.inventory.represented_bank_item_moves_like_cpp()
}

pub(crate) fn set_rep_guild_repair_bank_state(
    session: &mut WorldSession,
    state: Option<RepresentedGuildRepairBankStateLikeCpp>,
) {
    session
        .inventory
        .set_represented_guild_repair_bank_state_like_cpp(state)
}

pub(crate) fn rep_guild_repair_bank_withdraws(
    session: &WorldSession,
) -> &[RepresentedGuildRepairBankWithdrawLikeCpp] {
    session
        .inventory
        .represented_guild_repair_bank_withdraws_like_cpp()
}

pub(crate) fn player_bank_bag_slot_count(session: &WorldSession) -> u8 {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.player_bank_bag_slot_count_like_cpp(hub)
}

pub(crate) fn rep_bank_bag_slot_flag(session: &WorldSession, slot: usize) -> Option<u32> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_bank_bag_slot_flag_like_cpp(hub, slot)
}

pub(crate) fn set_rep_bank_bag_slot_flag(
    session: &mut WorldSession,
    slot: usize,
    value: u32,
) -> bool {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_represented_bank_bag_slot_flag_like_cpp(&mut hub, slot, value)
}
