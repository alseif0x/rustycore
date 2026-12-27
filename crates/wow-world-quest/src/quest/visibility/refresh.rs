// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Complete gameobject and spell-click visibility refresh scans.
//!
//! C++ anchor: `Player::UpdateVisibleGameobjectsOrSpellClicks`
//! (`src/server/game/Entities/Player/Player.cpp:24433-24496` at
//! `a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`) and `UpdateData::BuildPacket`
//! (`src/server/game/Entities/Object/Updates/UpdateData.cpp:40-63`). Moved out
//! of the Session boundary under #1263 F4 and repaired to emit one combined
//! `SMSG_UPDATE_OBJECT` packet per refresh under #1340 after paired live
//! C++/Rust 3.4.3.54261 capture (`docs/architecture/captures/`). The scans keep
//! their skip gates, the selected eligibility/condition reads, canonical
//! template hydration for untouched in-world quest GameObjects, and the
//! deterministic GameObject-then-spell-click block order inside the single
//! combined packet.

use wow_core::ObjectGuid;
use wow_data::spell_click::UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP;
use wow_packet::packets::update::{UnitDataValuesDeltaUpdate, UpdateBlock, UpdateObject};
use wow_world_core::session::{SessionCatalogs, VisibilityRefreshAccessLikeCpp};
use wow_world_entities::{RepresentedGameObjectUseState, WorldEntitiesState};

use super::{
    represented_gameobject_is_for_quests_like_cpp, represented_has_quest_for_gameobject_like_cpp,
};
use crate::SessionQuestState;

/// Participants the World shell lends to the moved scans.
///
/// These are the exact owners the original bodies read: the visible identity
/// set and canonical gameobject lookup, the represented use-state store, and
/// the catalogs/quest state the existing eligibility and condition providers
/// consume.
pub struct VisibilityRefreshCxLikeCpp<'a> {
    pub access: VisibilityRefreshAccessLikeCpp<'a>,
    pub catalogs: &'a SessionCatalogs,
    pub quest_state: &'a SessionQuestState,
    pub world_entities: &'a WorldEntitiesState,
    pub consumer_test: bool,
}

/// Session capabilities the moved scans invoke at their original points.
///
/// Each method is an existing operation the scan body already called: the
/// viewer-dependent `DynamicFlags` projection and the creature `NpcFlags`
/// values-update projection with its viewer-dependent spell-click filter. This
/// trait adds no session behaviour.
pub trait VisibilityRefreshHostLikeCpp {
    fn visibility_refresh_gameobject_dynamic_flags_like_cpp(
        &self,
        gameobject_entry: u32,
        state: &RepresentedGameObjectUseState,
    ) -> u32;

    fn visibility_refresh_unit_npc_flags_update_like_cpp(
        &self,
        guid: ObjectGuid,
        map_id: u16,
        packet_update: UnitDataValuesDeltaUpdate,
    ) -> UpdateObject;
}

fn sorted_visible_guids_like_cpp(cx: &VisibilityRefreshCxLikeCpp<'_>) -> Vec<ObjectGuid> {
    let mut guids = cx
        .access
        .client_visible_guids_snapshot_like_cpp()
        .into_iter()
        .collect::<Vec<_>>();
    guids.sort();
    guids
}

fn collect_visible_gameobject_refresh_blocks_like_cpp<H>(
    host: &H,
    cx: &VisibilityRefreshCxLikeCpp<'_>,
    visible_guids: &[ObjectGuid],
    blocks: &mut Vec<UpdateBlock>,
) where
    H: VisibilityRefreshHostLikeCpp,
{
    let map_id = cx.access.player_map_id_like_cpp();
    for &guid in visible_guids {
        if !guid.is_game_object() {
            continue;
        }
        let Some(access) = cx.access.canonical_gameobject_access_like_cpp(guid) else {
            continue;
        };
        let state = if let Some(state) = cx
            .world_entities
            .represented_gameobject_use_state_like_cpp(guid)
            .cloned()
        {
            state
        } else if let Some((go_type, dynamic_flags, gameobject_flags)) =
            cx.access.canonical_gameobject_refresh_state_like_cpp(guid)
        {
            let mut hydrated = RepresentedGameObjectUseState {
                go_type: Some(go_type),
                dynamic_flags,
                gameobject_flags,
                ..Default::default()
            };
            if let Some(template) = cx
                .catalogs
                .gameobject_template_lifecycle_store()
                .and_then(|store| store.get(access.entry))
            {
                let template_data =
                    wow_entities::GameObjectTemplateData::new(template.go_type, template.data);
                hydrated.chest_loot_source = template_data.chest_loot_source_like_cpp();
                hydrated.goober_use_source = template_data.goober_use_source_like_cpp();
                hydrated.gathering_node_loot_id = template_data
                    .gathering_node_use_source_like_cpp()
                    .map(|source| source.loot_id);
            }
            hydrated
        } else {
            continue;
        };
        let objective_refresh = represented_has_quest_for_gameobject_like_cpp(
            &cx.access.quest_objective_access_like_cpp(),
            cx.catalogs,
            cx.quest_state,
            access.entry,
            cx.consumer_test,
        );
        let relation_refresh = represented_gameobject_is_for_quests_like_cpp(
            cx.catalogs,
            &cx.access.quest_objective_access_like_cpp(),
            cx.quest_state,
            access.entry,
            &state,
            cx.consumer_test,
        );
        if !objective_refresh && !relation_refresh {
            continue;
        }

        let dynamic_flags =
            host.visibility_refresh_gameobject_dynamic_flags_like_cpp(access.entry, &state);
        let Some(update) =
            represented_gameobject_dynamic_flags_update_like_cpp(guid, map_id, dynamic_flags)
        else {
            continue;
        };
        blocks.extend(update.blocks);
    }
}

fn collect_visible_spell_click_refresh_blocks_like_cpp<H>(
    host: &H,
    cx: &VisibilityRefreshCxLikeCpp<'_>,
    visible_guids: &[ObjectGuid],
    blocks: &mut Vec<UpdateBlock>,
) where
    H: VisibilityRefreshHostLikeCpp,
{
    let Some(spell_click_store) = cx.catalogs.spell_catalogs.npc_spell_click_store.as_ref() else {
        return;
    };
    let Some(condition_store) = cx.catalogs.condition_store.as_ref() else {
        return;
    };

    let map_id = cx.access.player_map_id_like_cpp();
    for &guid in visible_guids {
        if !guid.is_creature_or_vehicle() {
            continue;
        }
        let Some(creature) = cx
            .world_entities
            .represented_spell_click_creature_snapshot_like_cpp(
                &cx.access.quest_objective_access_like_cpp(),
                guid,
            )
        else {
            continue;
        };
        if (u64::from(creature.npc_flags) & UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP) == 0 {
            continue;
        }
        let click_bounds = spell_click_store.spell_click_info_map_bounds_like_cpp(creature.entry);
        if !click_bounds.iter().any(|click| {
            wow_conditions::has_conditions_for_spell_click_event_like_cpp(
                condition_store,
                creature.entry,
                click.spell_id,
            )
        }) {
            continue;
        }

        let mut packet_update = UnitDataValuesDeltaUpdate::default();
        packet_update.changed_object_type_mask = 1 << wow_entities::TYPEID_UNIT;
        packet_update.unit_data_mask[113 / 32] |= 1 << (113 % 32);
        packet_update.unit_data_mask[114 / 32] |= 1 << (114 % 32);
        packet_update.npc_flags = [creature.npc_flags, 0];
        let update =
            host.visibility_refresh_unit_npc_flags_update_like_cpp(guid, map_id, packet_update);
        blocks.extend(update.blocks);
    }
}

/// Publish all collected `UPDATETYPE_VALUES` blocks in one combined
/// `SMSG_UPDATE_OBJECT` packet (`Player.cpp:24438,24494-24495`;
/// `UpdateData.cpp:40-63`). Suppresses emission when zero objects qualified.
fn publish_combined_refresh_blocks_like_cpp(
    cx: &VisibilityRefreshCxLikeCpp<'_>,
    blocks: Vec<UpdateBlock>,
) -> usize {
    let count = blocks.len();
    if count == 0 {
        return 0;
    }
    let update = UpdateObject {
        map_id: cx.access.player_map_id_like_cpp(),
        num_updates: count as u32,
        destroy_guids: Vec::new(),
        out_of_range_guids: Vec::new(),
        blocks,
    };
    cx.access.send_packet(&update);
    count
}

/// C++ `Player::UpdateVisibleGameobjectsOrSpellClicks` GameObject half.
///
/// Preserved skips: a visible identity that is not a gameobject, a missing
/// canonical gameobject (absent owner), a missing represented use-state, a
/// gameobject that neither advances an active objective nor is for quests, and
/// a `DynamicFlags` update the projection refuses to build. None of them
/// publishes; qualifying blocks are combined into one `SMSG_UPDATE_OBJECT`.
pub fn update_visible_gameobjects_like_cpp<H>(
    host: &H,
    cx: &VisibilityRefreshCxLikeCpp<'_>,
) -> usize
where
    H: VisibilityRefreshHostLikeCpp,
{
    let visible_guids = sorted_visible_guids_like_cpp(cx);
    let mut blocks = Vec::new();
    collect_visible_gameobject_refresh_blocks_like_cpp(host, cx, &visible_guids, &mut blocks);
    publish_combined_refresh_blocks_like_cpp(cx, blocks)
}

/// C++ `Player::UpdateVisibleGameobjectsOrSpellClicks` creature/spell-click half.
///
/// Preserved skips: an absent spell-click store or condition store aborts the
/// whole scan without publishing, a visible identity that is not a creature or
/// vehicle, a missing represented creature snapshot (absent owner), a creature
/// without `UNIT_NPC_FLAG_SPELLCLICK`, and click bounds whose any row has no
/// conditions for the spell-click event. Qualifying blocks are combined into
/// one `SMSG_UPDATE_OBJECT`.
pub fn update_visible_spell_clicks_like_cpp<H>(
    host: &H,
    cx: &VisibilityRefreshCxLikeCpp<'_>,
) -> usize
where
    H: VisibilityRefreshHostLikeCpp,
{
    let visible_guids = sorted_visible_guids_like_cpp(cx);
    let mut blocks = Vec::new();
    collect_visible_spell_click_refresh_blocks_like_cpp(host, cx, &visible_guids, &mut blocks);
    publish_combined_refresh_blocks_like_cpp(cx, blocks)
}

/// Complete C++ `Player::UpdateVisibleGameobjectsOrSpellClicks` combined
/// publication (`Player.cpp:24433-24496`): collects all qualifying GameObject
/// `ObjectData::DynamicFlags` and creature/vehicle `UnitData::NpcFlags[0]`
/// `UPDATETYPE_VALUES` blocks into one `UpdateObject` packet (deterministic
/// GameObject-before-spell-click block order) and sends nothing when zero
/// objects qualify.
pub fn update_visible_gameobjects_or_spell_clicks_like_cpp<H>(
    host: &H,
    cx: &VisibilityRefreshCxLikeCpp<'_>,
) -> usize
where
    H: VisibilityRefreshHostLikeCpp,
{
    let visible_guids = sorted_visible_guids_like_cpp(cx);
    if visible_guids.is_empty() {
        return 0;
    }
    let mut blocks = Vec::new();
    collect_visible_gameobject_refresh_blocks_like_cpp(host, cx, &visible_guids, &mut blocks);
    collect_visible_spell_click_refresh_blocks_like_cpp(host, cx, &visible_guids, &mut blocks);
    publish_combined_refresh_blocks_like_cpp(cx, blocks)
}

/// The GameObject `DynamicFlags` values update the refresh publishes.
pub fn represented_gameobject_dynamic_flags_update_like_cpp(
    guid: wow_core::ObjectGuid,
    map_id: u16,
    dynamic_flags: u32,
) -> Option<wow_packet::packets::update::UpdateObject> {
    let mut mask = wow_entities::UpdateMask::new(wow_entities::OBJECT_DATA_BITS);
    mask.set(wow_entities::OBJECT_DATA_PARENT_BIT);
    mask.set(wow_entities::OBJECT_DATA_DYNAMIC_FLAGS_BIT);
    let values_update = wow_entities::GameObjectValuesUpdate {
        changed_object_type_mask: 1 << wow_entities::TYPEID_OBJECT,
        object_data: Some(wow_entities::ObjectDataUpdate {
            mask,
            values: wow_entities::ObjectDataValues {
                entry_id: 0,
                dynamic_flags,
                scale: 0.0,
            },
        }),
        game_object_data: None,
    };
    wow_world_core::entity_update_bridge::game_object_values_update_to_update_object(
        guid,
        map_id,
        &values_update,
    )
}
