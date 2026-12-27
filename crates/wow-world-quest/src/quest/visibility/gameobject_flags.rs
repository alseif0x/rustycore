// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Selected GameObject viewer-state rules used during quest refresh.

use std::time::Instant;

use wow_core::ObjectGuid;
use wow_data::{PlayerConditionStore, is_player_meeting_condition_like_cpp};
use wow_entities::GoState;
use wow_world_core::session::{
    OwnedInventoryAccessLikeCpp, QuestObjectiveAccessLikeCpp, SessionCatalogs,
};
use wow_world_entities::{
    RepresentedGameObjectUseState, represented_gameobject_go_state_for_viewer_like_cpp,
};
use wow_world_inventory::InventoryState;

use super::QuestEligibilityCx;
use crate::SessionQuestState;
use crate::quest::dialog_status::RepresentedQuestGiverStatusSourceLikeCpp;
use crate::quest::objective_progress::current_quest_gameplay_snapshot_like_cpp;
use crate::quest::represented_gameobject_loot_ids_have_quest_loot_for_player_like_cpp;
use wow_world_player_conditions::PlayerConditionProjectionCxLikeCpp;

use super::super::objectives::QuestObjectiveProgressCx;

/// C++ `Player::SatisfyPlayerCondition` for a raw GameObject condition id.
///
/// The owned projection is built at this read point; the caller lends the
/// inert condition inputs so no mutable owner is retained here.
pub fn represented_meets_player_condition_id_like_cpp(
    conditions: &PlayerConditionProjectionCxLikeCpp<'_>,
    store: Option<&PlayerConditionStore>,
    player_condition_id: u32,
) -> bool {
    if player_condition_id == 0 {
        return true;
    }
    let Some(store) = store else {
        return false;
    };
    let Some(condition) = store.get(player_condition_id) else {
        return true;
    };
    let Some(values) = conditions.project_like_cpp() else {
        return false;
    };
    conditions
        .condition_context_like_cpp(&values)
        .is_some_and(|context| is_player_meeting_condition_like_cpp(condition, &context))
}

/// C++ `GameObject::ActivateToQuest` with its native per-type gates.
///
/// Free form so the World `&self` facade can reuse the exact same dialog,
/// condition and quest-loot gates without constructing a mutable quest-reward
/// context.
#[allow(clippy::too_many_arguments)]
pub fn represented_gameobject_activate_to_quest_like_cpp(
    owner: &QuestObjectiveAccessLikeCpp<'_>,
    catalogs: &SessionCatalogs,
    quest_state: &SessionQuestState,
    inventory: &InventoryState,
    inventory_access: &OwnedInventoryAccessLikeCpp<'_>,
    eligibility: &QuestEligibilityCx<'_>,
    gameobject_entry: u32,
    state: &RepresentedGameObjectUseState,
    fixture_fallback: bool,
) -> bool {
    if super::represented_has_quest_for_gameobject_like_cpp(
        owner,
        catalogs,
        quest_state,
        gameobject_entry,
        fixture_fallback,
    ) {
        return true;
    }

    if !super::represented_gameobject_is_for_quests_like_cpp(
        catalogs,
        owner,
        quest_state,
        gameobject_entry,
        state,
        fixture_fallback,
    ) {
        return false;
    }

    let current_status = |quest_id: u32| {
        current_quest_gameplay_snapshot_like_cpp(owner, quest_state, fixture_fallback).and_then(
            |state| {
                state
                    .statuses_like_cpp()
                    .get(&quest_id)
                    .map(|status| status.status)
            },
        )
    };
    let loot_ids_have_quest_loot = |loot_ids: Vec<u32>| {
        represented_gameobject_loot_ids_have_quest_loot_for_player_like_cpp(
            owner,
            inventory_access,
            catalogs,
            inventory,
            quest_state,
            loot_ids,
            fixture_fallback,
        )
    };

    match state.go_type.map(u32::from) {
        Some(wow_entities::GAMEOBJECT_TYPE_QUESTGIVER) => {
            let status = eligibility.get_represented_quest_giver_status_with_catalog_like_cpp(
                catalogs.quests.info_store.as_deref(),
                RepresentedQuestGiverStatusSourceLikeCpp::GameObject {
                    entry: gameobject_entry,
                },
            );
            status != wow_packet::packets::quest::quest_giver_status::NONE
                && status != wow_packet::packets::quest::quest_giver_status::FUTURE
        }
        Some(wow_entities::GAMEOBJECT_TYPE_CHEST) => {
            state.loot_state != Some(wow_entities::LootState::NotReady)
                && (state.chest_loot_source.is_some_and(|source| {
                    source.chest_quest_id != 0
                        && current_status(source.chest_quest_id)
                            == Some(wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP)
                }) || state.chest_loot_source.is_some_and(|source| {
                    loot_ids_have_quest_loot(source.loot_ids_like_cpp().to_vec())
                }))
        }
        Some(wow_entities::GAMEOBJECT_TYPE_GENERIC) => {
            super::represented_has_quest_for_gameobject_like_cpp(
                owner,
                catalogs,
                quest_state,
                gameobject_entry,
                fixture_fallback,
            )
        }
        Some(wow_entities::GAMEOBJECT_TYPE_GOOBER) => {
            state.goober_use_source.is_some_and(|source| {
                source.quest_id != 0
                    && current_status(source.quest_id)
                        == Some(wow_conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP)
            })
        }
        Some(wow_entities::GAMEOBJECT_TYPE_GATHERING_NODE) => state
            .gathering_node_loot_id
            .is_some_and(|loot_id| loot_ids_have_quest_loot(vec![loot_id])),
        _ => false,
    }
}

/// C++ `GameObject::GetDynamicFlags` viewer projection.
///
/// Free form so the World `&self` facade reuses the identical per-type and
/// condition gate assembly.
#[allow(clippy::too_many_arguments)]
pub fn represented_gameobject_dynamic_flags_for_player_like_cpp(
    owner: &QuestObjectiveAccessLikeCpp<'_>,
    catalogs: &SessionCatalogs,
    quest_state: &SessionQuestState,
    inventory: &InventoryState,
    inventory_access: &OwnedInventoryAccessLikeCpp<'_>,
    eligibility: &QuestEligibilityCx<'_>,
    player_guid: Option<ObjectGuid>,
    player_is_game_master: bool,
    gameobject_entry: u32,
    state: &RepresentedGameObjectUseState,
    fixture_fallback: bool,
) -> u32 {
    let mut dyn_flags = 0_u32;
    let path_progress =
        viewer_gameobject_path_progress_like_cpp(state.go_type, state.dynamic_flags);
    let activate_to_quest = represented_gameobject_activate_to_quest_like_cpp(
        owner,
        catalogs,
        quest_state,
        inventory,
        inventory_access,
        eligibility,
        gameobject_entry,
        state,
        fixture_fallback,
    );

    match state.go_type.map(u32::from) {
        Some(wow_entities::GAMEOBJECT_TYPE_QUESTGIVER) => {
            if activate_to_quest {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_ACTIVATE;
            }
        }
        Some(wow_entities::GAMEOBJECT_TYPE_CHEST) => {
            if activate_to_quest {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_ACTIVATE
                    | wow_entities::GO_DYNFLAG_LO_SPARKLE
                    | wow_entities::GO_DYNFLAG_LO_HIGHLIGHT;
            } else if player_is_game_master {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_ACTIVATE;
            }
        }
        Some(wow_entities::GAMEOBJECT_TYPE_GOOBER) => {
            if activate_to_quest {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_HIGHLIGHT;
                let state_for_player = represented_gameobject_go_state_for_viewer_like_cpp(
                    state,
                    player_guid,
                    Instant::now(),
                );
                if state_for_player != GoState::Active {
                    dyn_flags |= wow_entities::GO_DYNFLAG_LO_ACTIVATE;
                }
            } else if player_is_game_master {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_ACTIVATE;
            }
        }
        Some(wow_entities::GAMEOBJECT_TYPE_GENERIC) => {
            if activate_to_quest {
                dyn_flags |=
                    wow_entities::GO_DYNFLAG_LO_SPARKLE | wow_entities::GO_DYNFLAG_LO_HIGHLIGHT;
            }
        }
        Some(v)
            if v == wow_entities::GAMEOBJECT_TYPE_TRANSPORT
                || v == u32::from(wow_entities::GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT) =>
        {
            dyn_flags = state.dynamic_flags & 0xFFFF;
        }
        Some(wow_entities::GAMEOBJECT_TYPE_GATHERING_NODE) => {
            if activate_to_quest {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_ACTIVATE
                    | wow_entities::GO_DYNFLAG_LO_SPARKLE
                    | wow_entities::GO_DYNFLAG_LO_HIGHLIGHT;
            }
            let state_for_player = represented_gameobject_go_state_for_viewer_like_cpp(
                state,
                player_guid,
                Instant::now(),
            );
            if state_for_player == GoState::Active {
                dyn_flags |= wow_entities::GO_DYNFLAG_LO_DEPLETED;
            }
        }
        _ => {
            dyn_flags = state.dynamic_flags & 0xFFFF;
        }
    }

    if state.condition_id1.is_some_and(|id| {
        !represented_meets_player_condition_id_like_cpp(
            eligibility.conditions,
            catalogs.player_condition_store.as_deref(),
            id,
        )
    }) {
        dyn_flags |= wow_entities::GO_DYNFLAG_LO_NO_INTERACT;
    }

    (path_progress << 16) | dyn_flags
}

/// C++ `ViewerDependentValue<UF::ObjectData::DynamicFlagsTag>::GetValue`
/// (`ViewerDependentValues.h:90,117-123`): `pathProgress` defaults to `0xFFFF`
/// for all non-transport GameObjects; only `TRANSPORT` and `MAP_OBJ_TRANSPORT`
/// preserve the upper 16 bits from `objectData->DynamicFlags`.
fn viewer_gameobject_path_progress_like_cpp(
    go_type: Option<u8>,
    canonical_dynamic_flags: u32,
) -> u32 {
    match go_type.map(u32::from) {
        Some(v)
            if v == wow_entities::GAMEOBJECT_TYPE_TRANSPORT
                || v == u32::from(wow_entities::GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT) =>
        {
            (canonical_dynamic_flags >> 16) & 0xFFFF
        }
        _ => 0xFFFF,
    }
}

#[cfg(test)]
mod path_progress_tests {
    use super::viewer_gameobject_path_progress_like_cpp;

    #[test]
    fn viewer_path_progress_defaults_to_ffff_except_transports_like_cpp() {
        assert_eq!(
            viewer_gameobject_path_progress_like_cpp(
                Some(wow_entities::GAMEOBJECT_TYPE_CHEST as u8),
                0
            ),
            0xFFFF
        );
        assert_eq!(
            viewer_gameobject_path_progress_like_cpp(
                Some(wow_entities::GAMEOBJECT_TYPE_GOOBER as u8),
                0x1234_0004
            ),
            0xFFFF
        );
        assert_eq!(
            viewer_gameobject_path_progress_like_cpp(
                Some(wow_entities::GAMEOBJECT_TYPE_TRANSPORT as u8),
                0x1234_0040
            ),
            0x1234
        );
        assert_eq!(
            viewer_gameobject_path_progress_like_cpp(
                Some(wow_entities::GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT),
                0x5678_0040
            ),
            0x5678
        );
    }
}

impl QuestObjectiveProgressCx<'_, '_> {
    fn player_is_game_master_like_cpp(&self) -> bool {
        let access = self.reward.player.quest_objective_access_like_cpp();
        #[cfg(any(test, feature = "test-fixtures"))]
        {
            access.player_is_game_master_like_cpp(self.player_game_master_fixture) == Some(true)
        }
        #[cfg(not(any(test, feature = "test-fixtures")))]
        {
            access.player_is_game_master_like_cpp() == Some(true)
        }
    }

    pub(in crate::quest) fn represented_gameobject_dynamic_flags_for_player_like_cpp(
        &self,
        eligibility: &QuestEligibilityCx<'_>,
        gameobject_entry: u32,
        state: &RepresentedGameObjectUseState,
    ) -> u32 {
        let owner = self.reward.player.quest_objective_access_like_cpp();
        let inventory_access = self.reward.player.inventory_like_cpp();
        represented_gameobject_dynamic_flags_for_player_like_cpp(
            &owner,
            self.reward.catalogs,
            self.reward.quest_state,
            self.reward.inventory,
            &inventory_access,
            eligibility,
            self.reward.player.player_guid_like_cpp(),
            self.player_is_game_master_like_cpp(),
            gameobject_entry,
            state,
            self.reward.world_test_consumer,
        )
    }
}
