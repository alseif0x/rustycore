// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Borrowed inputs for the selected objective-drain operation.

use super::super::QuestRewardCx;
#[cfg(any(test, feature = "test-fixtures"))]
use super::super::QuestRewardReputationFixtureRefsLikeCpp;
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_world_entities::WorldEntitiesState;
use wow_world_loot::LootState;

/// Test-only inputs consumed by the existing registry publication phase.
#[cfg(any(test, feature = "test-fixtures"))]
pub struct QuestObjectiveRegistryFixtureRefsLikeCpp<'a> {
    pub(super) spell_state: &'a wow_world_spell::SessionSpellState,
    pub(super) position: &'a Option<wow_core::Position>,
    pub(super) faction_template: &'a Option<u32>,
    pub(super) transport:
        &'a Option<Box<wow_world_core::session::PlayerTransportLoginStateLikeCpp>>,
    pub(super) mount_vehicle: &'a Option<wow_entities::Vehicle>,
    pub(super) vehicle_seat_flags: &'a Option<i32>,
    pub(super) vehicle_seat_id: &'a Option<u32>,
    pub(super) pet_guid: &'a Option<ObjectGuid>,
}

#[cfg(any(test, feature = "test-fixtures"))]
impl<'a> QuestObjectiveRegistryFixtureRefsLikeCpp<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        spell_state: &'a wow_world_spell::SessionSpellState,
        position: &'a Option<wow_core::Position>,
        faction_template: &'a Option<u32>,
        transport: &'a Option<Box<wow_world_core::session::PlayerTransportLoginStateLikeCpp>>,
        mount_vehicle: &'a Option<wow_entities::Vehicle>,
        vehicle_seat_flags: &'a Option<i32>,
        vehicle_seat_id: &'a Option<u32>,
        pet_guid: &'a Option<ObjectGuid>,
    ) -> Self {
        Self {
            spell_state,
            position,
            faction_template,
            transport,
            mount_vehicle,
            vehicle_seat_flags,
            vehicle_seat_id,
            pet_guid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestObjectiveCompletionSpellLikeCpp {
    pub quest_id: u32,
    pub objective_id: u32,
    pub spell_id: u32,
    pub conversation_id: Option<u32>,
    pub target_guid: ObjectGuid,
    pub completion_state_changed: bool,
}

/// C++ `Conversation::CreateConversation` (`Player.cpp:16307-16308`,
/// `Conversation.cpp:90-107`) for a completed quest objective.
pub fn trigger_objective_completion_conversation_like_cpp(
    quest_state: &mut super::super::SessionQuestState,
    owner: &wow_world_core::session::QuestObjectiveAccessLikeCpp<'_>,
    quest_id: u32,
    objective_id: u32,
    conversation_id: u32,
) {
    if conversation_id == 0 {
        return;
    }
    let creator_guid = owner.player_guid_like_cpp().unwrap_or(ObjectGuid::EMPTY);
    let position = owner
        .player_position_like_cpp()
        .unwrap_or_else(|| wow_core::Position::new(0.0, 0.0, 0.0, 0.0));
    let map_id = owner.player_map_id_like_cpp();
    let mut conversation = wow_entities::Conversation::new();
    conversation
        .world_mut()
        .object_mut()
        .set_entry(conversation_id);
    conversation.set_creator_guid(creator_guid);
    conversation.relocate_stationary_position(position);
    quest_state.record_quest_objective_conversation_trigger_like_cpp(
        super::super::RepresentedQuestObjectiveConversationTriggerLikeCpp {
            quest_id,
            objective_id,
            conversation_id,
            creator_guid,
            private_owner_guid: creator_guid,
            map_id,
            position,
            conversation,
        },
    );
}

/// C++ `Player::UpdateQuestObjectiveProgress` (`Player.cpp:16301-16313`):
/// executes `CompletionEffect` in exact C++ order: `GameEventId`, then
/// `SpellId` (deferred to the session cast executor), then `ConversationId`
/// (inline when no `SpellId`, otherwise after `SpellId`), and marks
/// `UpdatePhaseShift` / `UpdateZoneAuras`.
#[allow(clippy::too_many_arguments)]
pub fn apply_objective_completion_effect_like_cpp(
    quest_state: &mut super::super::SessionQuestState,
    owner: &wow_world_core::session::QuestObjectiveAccessLikeCpp<'_>,
    map_store: Option<&wow_data::MapStore>,
    store: &wow_data::quest::QuestStore,
    quest_id: u32,
    objective_id: u32,
    completion_state_changed: bool,
    update_phase_shift: &mut bool,
    update_zone_auras: &mut bool,
) -> Option<QuestObjectiveCompletionSpellLikeCpp> {
    let effect = store
        .get(quest_id)
        .and_then(|quest| {
            quest
                .objectives
                .iter()
                .find(|objective| objective.id == objective_id)
        })
        .and_then(|objective| objective.completion_effect.as_ref())?;

    if let Some(game_event_id) = effect.game_event_id.filter(|id| *id != 0) {
        let map_id = owner.player_map_id_like_cpp();
        let map_entry = map_store.and_then(|maps| maps.get(u32::from(map_id)));
        quest_state.record_quest_objective_game_event_trigger_like_cpp(
            super::super::RepresentedQuestObjectiveGameEventTriggerLikeCpp {
                quest_id,
                objective_id,
                game_event_id,
                source_guid: owner.player_guid_like_cpp().unwrap_or(ObjectGuid::EMPTY),
                map_id,
                instanceable: map_entry.is_some_and(|entry| entry.is_instanceable_like_cpp()),
                is_scenario: map_entry.is_some_and(|entry| entry.is_scenario_like_cpp()),
            },
        );
    }

    if effect.update_phase_shift {
        *update_phase_shift = true;
    }
    if effect.update_zone_auras {
        *update_zone_auras = true;
    }

    let conversation_id = effect.conversation_id.filter(|id| *id != 0);
    if let Some(spell_id) = effect.spell_id.filter(|id| *id != 0) {
        if let Some(target_guid) = owner.player_guid_like_cpp() {
            return Some(QuestObjectiveCompletionSpellLikeCpp {
                quest_id,
                objective_id,
                spell_id,
                conversation_id,
                target_guid,
                completion_state_changed,
            });
        }
    }

    if let Some(conversation_id) = conversation_id {
        trigger_objective_completion_conversation_like_cpp(
            quest_state,
            owner,
            quest_id,
            objective_id,
            conversation_id,
        );
    }

    None
}

/// A borrowed view of the reward operation, the existing loot publication state
/// and the represented world entities the completion visibility refresh scans.
///
/// Objective completions reborrow the same selected Core owner for their nested reward;
/// this context never stores a World session or a callback into one.
pub struct QuestObjectiveProgressCx<'cx, 'session> {
    pub(in crate::quest) reward: &'cx mut QuestRewardCx<'session>,
    pub(super) loot: &'cx LootState,
    pub(in crate::quest) world_entities: &'cx WorldEntitiesState,
    pub(super) item_guid_generator: &'cx ObjectGuidGenerator,
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(super) reputation_fixture: &'cx mut QuestRewardReputationFixtureRefsLikeCpp<'session>,
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(super) xp_fixtures: &'cx mut super::super::reward::QuestXpGainFixtureRefsLikeCpp<'session>,
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(super) teleport_fixture: &'cx mut wow_world_core::session::state::TeleportState,
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(super) item_planning_fixtures:
        &'cx super::super::reward::QuestRewardItemPlanningFixtureRefsLikeCpp<'session>,
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(in crate::quest) player_game_master_fixture: &'cx bool,
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(super) registry_fixtures: QuestObjectiveRegistryFixtureRefsLikeCpp<'cx>,
    pub(super) deferred_completion_spell: Option<QuestObjectiveCompletionSpellLikeCpp>,
    pub(super) completion_state_refreshed: bool,
    pub(super) update_zone_auras: bool,
    pub(super) update_phase_shift: bool,
}
