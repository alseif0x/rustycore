// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::HashMap;
use std::sync::Arc;

use wow_constants::unit::PowerType;
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::BattlePetBreedQualityStore;
use wow_entities::{
    AuraCastProvenanceLikeCpp, Creature, LootState, MAX_POWERS_PER_CLASS, PlayerCurrency,
    PlayerWorldLocalState,
};
use wow_loot::OwnedLootAuthority;
use wow_map::MapKey;
use wow_map::map::GameObjectSetLootStateOutcomeLikeCpp;
use wow_packet::packets::misc::{BattlePetJournal, CufProfile, DeclinedNamesLikeCpp};
use wow_persistence::{GroupLootMoneyPersistencePortLikeCpp, PersistenceOutcomeLikeCpp};
use wow_world_core::session::battle_pet_adapter::RepresentedBattlePetLevelCriteriaLikeCpp;
use wow_world_core::session::persistence_capabilities::{
    CharacterPowerSnapshotLikeCpp, PlayerSaveToDbSnapshotLikeCpp,
    character_power_snapshot_values_like_cpp, loaded_character_power_snapshot_like_cpp,
};

use crate::handlers::test_support::battle_pet_helpers::bp_modify_name;
use crate::handlers::test_support::session_helpers::{player_currencies, set_player_currencies};
use crate::session::{
    AccountHeirloomSaveRowLikeCpp, AccountMountSaveRowLikeCpp, AccountToySaveRowLikeCpp,
    WorldSession,
};

// player_binding
pub(crate) fn set_player_char_points(session: &mut WorldSession, points: i32) -> bool {
    crate::session::hub_mut(session).set_player_character_points_like_cpp(points)
}

pub(crate) fn rep_can_swim_to_fly(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_can_swim_to_fly_transition_like_cpp()
}

pub(crate) fn resolved_can_swim_to_fly(session: &WorldSession) -> Option<bool> {
    crate::session::hub_ref(session).resolved_can_swim_to_fly_transition_like_cpp()
}

pub(crate) fn set_player_faction_template(session: &mut WorldSession, faction_template: u32) {
    crate::session::hub_mut(session).set_player_faction_template_like_cpp(faction_template)
}

pub(crate) fn resolved_player_scale_duration(session: &WorldSession) -> Option<i32> {
    crate::session::hub_ref(session).resolved_player_scale_duration_like_cpp()
}

pub(crate) fn player_world_local_state(session: &WorldSession) -> Option<PlayerWorldLocalState> {
    crate::session::hub_ref(session).player_world_local_state_like_cpp()
}

pub(crate) fn set_player_create_mode(session: &mut WorldSession, create_mode: u8) -> bool {
    crate::session::hub_mut(session).set_player_create_mode_like_cpp(create_mode)
}

pub(crate) fn set_player_liquid_status(session: &mut WorldSession, status: u32) {
    crate::canonical_player_sync::sync_player_liquid_status_like_cpp(session, status);
}

pub(crate) fn set_player_level(session: &mut WorldSession, level: u8) {
    let catalogs = &session.catalogs;
    let quest_state = &session.quest_state;
    let world_test_consumer = cfg!(test);
    let mut player = session.core.quest_reward_player_access_like_cpp(
        &session.fixtures.identity.player_race,
        &session.fixtures.identity.player_class,
    );
    wow_world_quest::QuestRewardCx::set_player_level_and_refresh_talent_points_like_cpp(
        &mut player,
        level,
        catalogs,
        quest_state,
        world_test_consumer,
        &mut session.fixtures.identity.player_level,
        &session
            .fixtures
            .progression
            .represented_gray_level_script_overrides_like_cpp,
        &session.fixtures.progression.represented_talents_like_cpp,
        &session
            .fixtures
            .progression
            .represented_active_talent_group_like_cpp,
        &mut session
            .fixtures
            .progression
            .player_character_points_like_cpp,
    );
}

// loot/operations
pub(crate) fn read_creature_loot_auth(
    session: &WorldSession,
    guid: ObjectGuid,
) -> Option<OwnedLootAuthority> {
    let (state, hub) = crate::session::split_loot_ref(session);
    state.read_canonical_creature_loot_authority_like_cpp(hub, guid)
}

pub(crate) fn read_go_loot_auth(
    session: &WorldSession,
    guid: ObjectGuid,
) -> Option<OwnedLootAuthority> {
    let (state, hub) = crate::session::split_loot_ref(session);
    state.read_canonical_gameobject_loot_authority_like_cpp(hub, guid)
}

pub(crate) fn session_loot_spec_id(session: &WorldSession) -> Option<u32> {
    let (state, hub) = crate::session::split_loot_ref(session);
    state.loot_specialization_id_like_cpp(hub)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn set_go_loot_state_if_fully_looted(
    session: &mut WorldSession,
    guid: ObjectGuid,
    authority: &OwnedLootAuthority,
    object_generation: u64,
    lifecycle_revision: u64,
    state: LootState,
    unit_guid: Option<ObjectGuid>,
    chest_restock_time_secs: u32,
    shared_loot_is_changed_like_cpp: bool,
) -> Option<GameObjectSetLootStateOutcomeLikeCpp> {
    let (owner, mut hub) = crate::session::split_loot_mut(session);
    owner.set_canonical_gameobject_loot_state_if_fully_looted_observation_like_cpp(
        &mut hub,
        guid,
        authority,
        object_generation,
        lifecycle_revision,
        state,
        unit_guid,
        chest_restock_time_secs,
        shared_loot_is_changed_like_cpp,
    )
}

pub(crate) fn set_active_loot_guid(session: &mut WorldSession, guid: ObjectGuid) {
    session.loot.set_active_loot_guid(guid)
}

pub(crate) fn is_active_loot_guid(session: &WorldSession, guid: ObjectGuid) -> bool {
    session.loot.is_active_loot_guid(guid)
}

pub(crate) fn read_creature_loot_auth_on_map(
    session: &WorldSession,
    guid: ObjectGuid,
    map_key: MapKey,
) -> Option<OwnedLootAuthority> {
    let (state, hub) = crate::session::split_loot_ref(session);
    state.read_canonical_creature_loot_authority_on_map_like_cpp(hub, guid, map_key)
}

pub(crate) fn set_group_loot_money_port(
    session: &mut WorldSession,
    port: Arc<dyn GroupLootMoneyPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_group_loot_money_persistence_port_like_cpp(port)
}

pub(crate) fn set_pass_on_group_loot(session: &mut WorldSession, value: bool) -> bool {
    let (state, mut hub) = crate::session::split_loot_mut(session);
    state.set_pass_on_group_loot_like_cpp(&mut hub, value)
}

pub(crate) fn set_loot_spec_id(session: &mut WorldSession, spec_id: u32) -> bool {
    let (state, mut hub) = crate::session::split_loot_mut(session);
    state.set_loot_specialization_id_like_cpp(&mut hub, spec_id)
}

// world_entities/creature
pub(crate) fn creature_display_power_for_class(session: &WorldSession, unit_class: u8) -> u8 {
    session
        .catalogs
        .creature_display_power_for_class_like_cpp(unit_class)
}

pub(crate) fn mutate_canonical_creature<R>(
    session: &mut WorldSession,
    guid: ObjectGuid,
    f: impl FnOnce(&mut Creature) -> R,
) -> Option<R> {
    session
        .core
        .mutate_canonical_creature_by_guid_like_cpp(guid, f)
}

pub(crate) fn set_canonical_creature_private_owner(
    session: &mut WorldSession,
    guid: ObjectGuid,
    owner: ObjectGuid,
) -> bool {
    session
        .core
        .mutate_canonical_creature_by_guid_like_cpp(guid, |creature| {
            creature.unit_mut().set_private_object_owner_like_cpp(owner);
        })
        .is_some()
}

pub(crate) async fn talked_to_creature_with_gen(
    session: &mut WorldSession,
    item_guid_generator: &ObjectGuidGenerator,
    creature_entry: u32,
    creature_guid: ObjectGuid,
) {
    session
        .quest_objective_operation_like_cpp(
            item_guid_generator,
            crate::session::quest::QuestObjectiveOperationLikeCpp::StoringValue {
                objective_type: 3,
                object_id: creature_entry as i32,
                add_count: 1,
                credit_guid: creature_guid,
            },
        )
        .await;
}

pub(crate) fn apply_creature_aura(
    session: &mut WorldSession,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_mask: u32,
    duration_ms: u32,
) -> Result<(), &'static str> {
    wow_world_entities::apply_creature_aura_with_provenance_like_cpp(
        session,
        spell_id,
        caster_guid,
        target_guid,
        effect_mask,
        duration_ms,
        AuraCastProvenanceLikeCpp::default(),
    )
}

// combat/vitals
pub(crate) fn session_player_health(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).player_health_like_cpp()
}

pub(crate) fn canonical_player_power_snapshot(
    session: &WorldSession,
    power_type: PowerType,
) -> Option<(i32, i32)> {
    session
        .core
        .canonical_player_power_snapshot_like_cpp(power_type)
}

pub(crate) fn sync_player_primary_power(
    session: &mut WorldSession,
    power_type: PowerType,
    current: i32,
    max: i32,
    base_mana: i32,
) -> bool {
    crate::session::hub_mut(session)
        .sync_canonical_player_primary_power_like_cpp(power_type, current, max, base_mana)
}

pub(crate) fn canonical_player_health_snapshot(session: &WorldSession) -> Option<(u32, u32)> {
    session.core.canonical_player_snapshot_like_cpp(|player| {
        (
            player.unit().data().health.min(u64::from(u32::MAX)) as u32,
            player.unit().data().max_health.min(u64::from(u32::MAX)) as u32,
        )
    })
}

fn resolved_player_power_values(session: &WorldSession) -> Option<[i32; MAX_POWERS_PER_CLASS]> {
    let canonical = session
        .core
        .with_owned_player_like_cpp(|player| player.unit().data().power);
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return session
            .core
            .mutate_canonical_player_like_cpp(|player| player.unit().data().power);
    }
    canonical
}

fn resolved_player_power_snapshot(session: &WorldSession) -> Option<CharacterPowerSnapshotLikeCpp> {
    let canonical =
        resolved_player_power_values(session).map(loaded_character_power_snapshot_like_cpp);
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return Some(session.fixtures.combat.represented_player_powers_like_cpp);
    }
    canonical
}

pub(crate) fn rep_player_power_values(
    session: &WorldSession,
) -> Option<[i32; MAX_POWERS_PER_CLASS]> {
    let canonical = resolved_player_power_values(session);
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return character_power_snapshot_values_like_cpp(
            &session.fixtures.combat.represented_player_powers_like_cpp,
        );
    }
    canonical
}

pub(crate) fn set_session_player_health(session: &mut WorldSession, health: u32, max_health: u32) {
    let _ =
        crate::session::hub_mut(session).sync_canonical_player_health_like_cpp(health, max_health);
    session.sync_player_registry_state_like_cpp();
}

// pets/battle_pet_journal
pub(crate) fn set_bpet_breed_quality_store(
    session: &mut WorldSession,
    store: Arc<BattlePetBreedQualityStore>,
) {
    session
        .fixtures
        .pets
        .set_battle_pet_breed_quality_store(store)
}

pub(crate) fn set_rep_bpet_xp_per_level(session: &mut WorldSession, level: u16, xp_per_level: u16) {
    session
        .fixtures
        .pets
        .set_represented_battle_pet_xp_per_level_like_cpp(level, xp_per_level)
}

pub(crate) fn rep_bpet_level_criteria(
    session: &WorldSession,
) -> &[RepresentedBattlePetLevelCriteriaLikeCpp] {
    session
        .fixtures
        .pets
        .represented_battle_pet_level_criteria_like_cpp()
}

pub(crate) fn rep_bpet_active_level_criteria(
    session: &WorldSession,
) -> &[RepresentedBattlePetLevelCriteriaLikeCpp] {
    session
        .fixtures
        .pets
        .represented_battle_pet_active_level_criteria_like_cpp()
}

pub(crate) fn rep_bpet_journal(session: &WorldSession) -> Option<BattlePetJournal> {
    wow_world_inventory::represented_battle_pet_journal_like_cpp(
        crate::session::hub_ref(session),
        &session.lifecycle,
        cfg!(test),
    )
}

pub(crate) async fn bpet_modify_name_durable(
    session: &mut WorldSession,
    pet_guid: ObjectGuid,
    name: String,
    declined_names: Option<DeclinedNamesLikeCpp>,
    timestamp: i64,
) -> bool {
    let Some(attachment) = session.lifecycle.battle_pet_account_attachment_like_cpp() else {
        return bp_modify_name(session, pet_guid, name, declined_names, timestamp);
    };
    let owner = Arc::clone(attachment.owner_like_cpp());
    let lease = attachment.lease_id_like_cpp();
    match owner
        .try_mutate_pet_like_cpp(lease, pet_guid, move |pet| {
            pet.name = name;
            pet.name_timestamp = timestamp;
            pet.declined_names = declined_names;
        })
        .await
    {
        Ok(_) => true,
        Err(error) => {
            crate::session::hub_ref(session).log_battle_pet_mutation_failure_like_cpp(
                "modify name",
                pet_guid,
                &error,
            );
            false
        }
    }
}

// persistence/save
pub(crate) fn acct_heirloom_save_rows(
    session: &WorldSession,
) -> Option<Vec<AccountHeirloomSaveRowLikeCpp>> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_heirloom_save_rows_like_cpp(hub)
}

pub(crate) fn acct_toy_save_rows(session: &WorldSession) -> Option<Vec<AccountToySaveRowLikeCpp>> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_toy_save_rows_like_cpp(hub)
}

pub(crate) fn acct_mount_save_rows(
    session: &WorldSession,
) -> Option<Vec<AccountMountSaveRowLikeCpp>> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.account_mount_save_rows_like_cpp(hub)
}

pub(crate) fn fixture_player_save_snapshot(
    session: &WorldSession,
) -> Option<PlayerSaveToDbSnapshotLikeCpp> {
    let guid = session.player_guid()?;
    let powers = resolved_player_power_snapshot(session)?;
    let xp = crate::session::hub_ref(session).resolved_player_xp_like_cpp()?;
    let (inventory, hub) = crate::session::split_inventory_ref(session);
    let money = inventory.resolved_player_money_like_cpp(hub)?;
    let level = crate::session::hub_ref(session).player_level_like_cpp();
    let pending_teleport_destination =
        wow_world_entities::pending_teleport_save_destination_like_cpp(session);
    if let Some(snapshot) =
        wow_world_core::session::PlayerSaveOwnerAccessLikeCpp::fixture_canonical_header_like_cpp(
            &session.core,
            guid,
            level,
            xp,
            money,
            powers,
            pending_teleport_destination,
        )
    {
        return Some(snapshot);
    }

    let (map_id, instance_id, position) =
        if let Some((map_id, position)) = pending_teleport_destination {
            (map_id, 0, position)
        } else {
            (
                session.core.player_map_id_like_cpp(),
                session
                    .core
                    .current_canonical_player_map_key_like_cpp()
                    .map(|key| key.instance_id)
                    .unwrap_or(0),
                crate::session::hub_ref(session).player_position_like_cpp()?,
            )
        };

    let (health, max_health, _) =
        crate::session::hub_ref(session).resolved_player_vitals_like_cpp()?;
    Some(PlayerSaveToDbSnapshotLikeCpp {
        guid,
        map_id,
        instance_id,
        position,
        level: crate::session::hub_ref(session).player_level_like_cpp(),
        xp,
        money,
        health,
        max_health,
        powers,
    })
}

pub(crate) fn current_player_save_snapshot(
    session: &WorldSession,
) -> Option<PlayerSaveToDbSnapshotLikeCpp> {
    if session.core.player_handle_like_cpp.is_none() {
        return fixture_player_save_snapshot(session);
    }
    wow_world_core::session::PlayerSaveOwnerAccessLikeCpp::header_like_cpp(&session.core)
}

pub(crate) async fn persist_standalone_currency_save(
    session: &mut WorldSession,
    character_guid: u64,
    pre_save_snapshot: HashMap<u32, PlayerCurrency>,
) -> Result<(), PersistenceOutcomeLikeCpp> {
    let Some(port) = session
        .lifecycle
        .player_lifecycle_port_like_cpp()
        .map(Arc::clone)
    else {
        return Ok(());
    };
    let Some(mut currencies) = player_currencies(session) else {
        return Err(PersistenceOutcomeLikeCpp::Failed {
            reason: "canonical Player currency owner is unavailable".to_string(),
        });
    };
    let request = session
        .catalogs
        .plan_player_currency_save_like_cpp(character_guid, &mut currencies);
    if !set_player_currencies(session, currencies) {
        return Err(PersistenceOutcomeLikeCpp::Failed {
            reason: "canonical Player currency owner became unavailable".to_string(),
        });
    }
    let outcome = port.persist_currency_save_like_cpp(request).await;
    if matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. }) {
        Ok(())
    } else {
        set_player_currencies(session, pre_save_snapshot);
        Err(outcome)
    }
}

pub(crate) fn has_complete_skill_save_auth(session: &WorldSession) -> bool {
    crate::session::hub_ref(session)
        .complete_player_skill_records_like_cpp()
        .zip(crate::session::hub_ref(session).complete_player_skill_occupied_slots_like_cpp())
        .is_some_and(|(skills, occupied_slots)| skills.len() == usize::from(occupied_slots))
}

pub(crate) fn rep_save_cuf_profiles(session: &mut WorldSession, profiles: Vec<CufProfile>) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state.represented_save_cuf_profiles_like_cpp(&mut hub, profiles)
}
