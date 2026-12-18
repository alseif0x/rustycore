// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.27 SmartAI GameObject, InstanceData, Teleport, Quest & Item
//! action executors (`SmartScript.cpp`, L7 / L15 / #48):
//! - `ActivateGObject` (`SMART_ACTION_ACTIVATE_GOBJECT = 9`): sets `GO_READY`,
//!   transitions `GoState::Active`, and marks `LootState::Activated` (`UseDoorOrButton`).
//! - `ResetGObject` (`SMART_ACTION_RESET_GOBJECT = 32`): resets active GOs to
//!   `GoState::Ready` and `LootState::JustDeactivated` (`ResetDoorOrButton`).
//! - `SummonGo` (`SMART_ACTION_SUMMON_GO = 50`): spawns a temporary `GameObject`
//!   on the canonical `Map` with optional despawn time.
//! - `SetInstData` (`SMART_ACTION_SET_INST_DATA = 34`): emits structured
//!   `SmartScriptInstanceDataEventLikeCpp` (`SetData` / `SetBossState`).
//! - `Teleport` (`SMART_ACTION_TELEPORT = 62`): near-teleports creatures and
//!   same-map players immediately and emits `SmartScriptPendingTeleportLikeCpp`.
//! - `RemoveItem` (`SMART_ACTION_REMOVE_ITEM = 57`): removes up to `count` of
//!   `item_id` from canonical player inventory slots & item objects.
//! - `OfferQuest` (`SMART_ACTION_OFFER_QUEST = 7`) and `AddItem` (`56`):
//!   directly adds quests when `direct_add` is set and queues structured
//!   `SmartScriptPendingPlayerActionLikeCpp` intents for dialog/template ops.

use std::sync::atomic::{AtomicI64, Ordering};

use wow_ai::{SmartActionOutput, SmartTargetSpec, SmartTargetType};
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    BASE_MOVE_SPEED, GameObject, GoState, ItemObjectUpdateLikeCpp, LootState, MapObjectRecord,
    PlayerQuestStatusRecord,
};
use wow_map::{MapManager, SpawnObjectType};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{OverrideLight, TriggerCinematic, TriggerMovie, Weather};
use wow_packet::packets::spell::PlaySpellVisualKit;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_actions::broadcast_creature_packet_to_nearby_recipients;
use crate::smart_script_runtime::SmartScriptTickSummaryLikeCpp;
use crate::smart_script_world_actions::{
    is_nonzero_position, push_packet_to_player, resolve_player_targets,
};

/// C++ `QUEST_STATUS_INCOMPLETE` (`QuestDef.h`).
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;

/// Non-colliding counter range for runtime SmartAI summoned GameObjects.
static SMART_GO_SUMMON_COUNTER: AtomicI64 = AtomicI64::new(0x4800_0000);

fn next_smart_go_summon_low_guid() -> i64 {
    SMART_GO_SUMMON_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Structured instance-script mutation emitted by `SMART_ACTION_SET_INST_DATA`
/// (`SmartScript.cpp:968-1000`) or `SMART_ACTION_SET_INST_DATA64` (`1001-1024`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartScriptInstanceDataEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub field: u32,
    pub data: u32,
    pub is_boss_state: bool,
    pub guid: Option<ObjectGuid>,
}

/// Structured player teleport emitted by `SMART_ACTION_TELEPORT`
/// (`SmartScript.cpp:1330-1340`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmartScriptPendingTeleportLikeCpp {
    pub player_guid: ObjectGuid,
    pub map_id: u32,
    pub position: Position,
    pub same_map: bool,
}

/// Structured session/template-dependent player action emitted by SmartAI
/// (`SMART_ACTION_OFFER_QUEST` dialog mode, `SMART_ACTION_ADD_ITEM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartScriptPendingPlayerActionLikeCpp {
    OfferQuestDialog {
        player_guid: ObjectGuid,
        quest_id: u32,
        giver_guid: ObjectGuid,
    },
    AddItem {
        player_guid: ObjectGuid,
        item_id: u32,
        count: u32,
    },
}

/// Resolve target GameObject GUIDs on `map` from a SmartAI `SmartTargetSpec`.
fn resolve_gameobject_targets_like_cpp(
    map: &wow_map::Map,
    source_pos: Position,
    target: &SmartTargetSpec,
) -> Vec<ObjectGuid> {
    let mut out = Vec::new();
    match target.target_type {
        SmartTargetType::Stored => {
            for &g in &target.stored {
                if g.is_game_object() && !out.contains(&g) {
                    out.push(g);
                }
            }
        }
        SmartTargetType::GameObjectGuid => {
            let spawn_id = u64::from(target.params[0]);
            if spawn_id != 0 {
                for g in map.gameobject_spawn_id_store_guids_like_cpp(spawn_id) {
                    if !out.contains(&g) {
                        out.push(g);
                    }
                }
            }
        }
        SmartTargetType::GameObjectRange
        | SmartTargetType::GameObjectDistance
        | SmartTargetType::ClosestGameObject => {
            let entry_filter = target.params[0];
            let (min_dist, max_dist) = match target.target_type {
                SmartTargetType::GameObjectRange => {
                    let min_d = target.params[1] as f32;
                    let max_d = (target.params[2].max(1)) as f32;
                    (min_d, max_d)
                }
                _ => {
                    let max_d = (target.params[1].max(1)) as f32;
                    (0.0, max_d)
                }
            };
            let min_sq = min_dist * min_dist;
            let max_sq = max_dist * max_dist;
            let nearby = map.nearby_cell_guids_like_cpp(source_pos.x, source_pos.y, max_dist);
            let mut candidates: Vec<(f32, ObjectGuid)> = Vec::new();
            for go_guid in nearby.grid.gameobjects {
                let Some(go) = map.get_typed_game_object(go_guid) else {
                    continue;
                };
                if entry_filter != 0 && go.world().object().entry() != entry_filter {
                    continue;
                }
                let dist_sq = source_pos.distance_sq(&go.world().position());
                if dist_sq >= min_sq && dist_sq <= max_sq {
                    candidates.push((dist_sq, go_guid));
                }
            }
            candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
            if target.target_type == SmartTargetType::ClosestGameObject {
                if let Some((_, best)) = candidates.first() {
                    out.push(*best);
                }
            } else {
                for (_, g) in candidates {
                    if !out.contains(&g) {
                        out.push(g);
                    }
                }
            }
        }
        _ => {
            if let Some(inv) = target.invoker
                && inv.is_game_object()
            {
                out.push(inv);
            }
            for &g in &target.stored {
                if g.is_game_object() && !out.contains(&g) {
                    out.push(g);
                }
            }
        }
    }
    out
}

/// Remove up to `count` units of `item_id` from a canonical player's carried
/// inventory (`SmartScript.cpp:1314-1324`, `Player::DestroyItemCount`).
fn remove_player_item_count_like_cpp(
    player: &mut wow_entities::Player,
    item_id: u32,
    count: u32,
) -> u32 {
    if item_id == 0 || count == 0 {
        return 0;
    }
    let mut matching_slots: Vec<(u8, ObjectGuid)> = player
        .inventory_runtime_like_cpp()
        .inventory_items()
        .iter()
        .filter(|(_, rec)| rec.entry_id == item_id)
        .map(|(&slot, rec)| (slot, rec.guid))
        .collect();
    matching_slots.sort_unstable_by_key(|(slot, _)| *slot);

    let mut remaining = count;
    let mut removed_total = 0u32;
    for (slot, item_guid) in matching_slots {
        if remaining == 0 {
            break;
        }
        let stack_count = player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&item_guid)
            .map_or(1, |item| item.count().max(1));
        if stack_count <= remaining {
            player
                .inventory_runtime_mut_like_cpp()
                .remove_item_from_slot_like_cpp(slot);
            player
                .inventory_runtime_mut_like_cpp()
                .remove_item_object_like_cpp(item_guid);
            remaining -= stack_count;
            removed_total = removed_total.saturating_add(stack_count);
        } else {
            let new_count = stack_count - remaining;
            player
                .inventory_runtime_mut_like_cpp()
                .apply_item_object_updates_like_cpp(
                    item_guid,
                    &[ItemObjectUpdateLikeCpp::SetCount(new_count)],
                );
            removed_total = removed_total.saturating_add(remaining);
            remaining = 0;
        }
    }
    removed_total
}

pub(crate) fn resolve_unit_targets_like_cpp(
    source_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<ObjectGuid> {
    let mut targets = Vec::new();
    match target.target_type {
        SmartTargetType::Self_ | SmartTargetType::None => targets.push(source_guid),
        SmartTargetType::ActionInvoker | SmartTargetType::ActionInvokerVehicle => {
            if let Some(inv) = target.invoker {
                targets.push(inv);
            }
        }
        _ => {
            for g in resolve_player_targets(target, map_id, instance_id, false, recipients) {
                if !targets.contains(&g) {
                    targets.push(g);
                }
            }
            for &g in &target.stored {
                if !targets.contains(&g) {
                    targets.push(g);
                }
            }
        }
    }
    targets
}

/// Execute Wave P2.27+ SmartAI GameObject, InstanceData, Teleport, Quest,
/// Item, and extended phase/weather/visual actions on the canonical `Map`.
/// Unhandled actions are returned as `Some`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_go_and_player_smart_action_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    action: SmartActionOutput,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    broadcast_range: f32,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> Option<SmartActionOutput> {
    match action {
        SmartActionOutput::GoSetLootState { state, target } => {
            let loot_state = match state {
                0 => Some(LootState::NotReady),
                1 => Some(LootState::Ready),
                2 => Some(LootState::Activated),
                3 => Some(LootState::JustDeactivated),
                _ => None,
            };
            let (Some(loot_state), Some(map_entry)) =
                (loot_state, map_guard.find_map_mut(u32::from(map_id), instance_id))
            else {
                return None;
            };
            let source_pos = map_entry
                .map()
                .get_typed_creature(guid)
                .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
            let go_guids = resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target);
            let now = unix_now();
            for go_guid in go_guids {
                if map_entry
                    .map_mut()
                    .set_gameobject_loot_state_like_cpp(go_guid, loot_state, Some(guid), now, 0, false)
                    .new_loot_state
                    == Some(loot_state)
                {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::GoSetGoState { state, target } => {
            let go_state = match state {
                0 => Some(GoState::Active),
                1 => Some(GoState::Ready),
                2 => Some(GoState::Destroyed),
                24 => Some(GoState::TransportActive),
                25 => Some(GoState::TransportStopped),
                _ => None,
            };
            let (Some(go_state), Some(map_entry)) =
                (go_state, map_guard.find_map_mut(u32::from(map_id), instance_id))
            else {
                return None;
            };
            let source_pos = map_entry
                .map()
                .get_typed_creature(guid)
                .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
            let go_guids = resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target);
            for go_guid in go_guids {
                if map_entry
                    .map_mut()
                    .set_gameobject_go_state_like_cpp(go_guid, go_state)
                    .new_state
                    == Some(go_state as i8)
                {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::ActivateGObject { target } => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let source_pos = map_entry
                .map()
                .get_typed_creature(guid)
                .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
            let go_guids = resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target);
            let now = unix_now();
            for go_guid in go_guids {
                // C++ SmartScript.cpp:714-715: SetLootState(GO_READY); UseDoorOrButton(0, false, unit);
                let _ = map_entry.map_mut().set_gameobject_loot_state_like_cpp(
                    go_guid,
                    LootState::Ready,
                    None,
                    now,
                    0,
                    false,
                );
                let _ = map_entry
                    .map_mut()
                    .set_gameobject_go_state_like_cpp(go_guid, GoState::Active);
                let _ = map_entry.map_mut().set_gameobject_loot_state_like_cpp(
                    go_guid,
                    LootState::Activated,
                    Some(guid),
                    now,
                    0,
                    false,
                );
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::ResetGObject { target } => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let source_pos = map_entry
                .map()
                .get_typed_creature(guid)
                .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
            let go_guids = resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target);
            let now = unix_now();
            for go_guid in go_guids {
                let needs_reset = map_entry
                    .map()
                    .get_typed_game_object(go_guid)
                    .is_some_and(|go| {
                        !matches!(go.loot_state(), LootState::Ready | LootState::JustDeactivated)
                    });
                if !needs_reset {
                    continue;
                }
                // C++ GameObject::ResetDoorOrButton (GameObject.cpp:2296-2306)
                let _ = map_entry
                    .map_mut()
                    .set_gameobject_go_state_like_cpp(go_guid, GoState::Ready);
                let _ = map_entry.map_mut().set_gameobject_loot_state_like_cpp(
                    go_guid,
                    LootState::JustDeactivated,
                    None,
                    now,
                    0,
                    false,
                );
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::SummonGo {
            entry,
            despawn_secs,
            target,
        } => {
            if entry == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let Some(summoner_pos) = map_entry
                .map()
                .get_typed_creature(guid)
                .map(|c| c.position())
            else {
                return None;
            };
            let spawn_pos = if is_nonzero_position(target.position) {
                target.position
            } else {
                summoner_pos
            };
            let low_guid = next_smart_go_summon_low_guid();
            let go_guid =
                ObjectGuid::create_gameobject_like_cpp(guid.realm_id(), map_id, entry, low_guid);
            let mut go = GameObject::new();
            go.world_mut().object_mut().create(go_guid);
            go.world_mut().object_mut().set_entry(entry);
            if go.world_mut().set_map(u32::from(map_id), instance_id).is_err() {
                return None;
            }
            go.world_mut().relocate(spawn_pos);
            go.set_go_state(GoState::Ready);
            go.set_loot_state(LootState::Ready, Some(guid));
            if despawn_secs > 0 {
                go.set_respawn_time(unix_now().saturating_add(i64::from(despawn_secs)));
            }
            let Ok(record) = MapObjectRecord::new_game_object(go) else {
                return None;
            };
            if map_entry
                .map_mut()
                .add_map_object_record_to_map_like_cpp(record)
                .is_ok()
            {
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::SetInstData {
            field,
            data,
            is_boss_state,
        } => {
            summary
                .instance_data_events
                .push(SmartScriptInstanceDataEventLikeCpp {
                    map_id,
                    instance_id,
                    field,
                    data,
                    is_boss_state,
                    guid: None,
                });
            summary.state_mutations += 1;
            None
        }
        SmartActionOutput::SetInstData64 { field, target } => {
            let first = if matches!(
                target.target_type,
                SmartTargetType::ClosestGameObject
                    | SmartTargetType::GameObjectGuid
                    | SmartTargetType::GameObjectRange
                    | SmartTargetType::GameObjectDistance
            ) {
                map_guard
                    .find_map(u32::from(map_id), instance_id)
                    .and_then(|map_entry| {
                        let source_pos = map_entry
                            .map()
                            .get_typed_creature(guid)
                            .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
                        resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target)
                            .into_iter()
                            .next()
                    })
            } else {
                resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                    .into_iter()
                    .next()
            };
            if let Some(target_guid) = first {
                summary
                    .instance_data_events
                    .push(SmartScriptInstanceDataEventLikeCpp {
                        map_id,
                        instance_id,
                        field,
                        data: 0,
                        is_boss_state: false,
                        guid: Some(target_guid),
                    });
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::Teleport {
            map_id: dest_map_id,
            position,
            target,
        } => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            // Creature self/target near-teleport (`SmartScript.cpp:1336-1337`).
            if target.target_type == SmartTargetType::Self_ {
                if map_entry
                    .map_mut()
                    .relocate_map_object_like_cpp(guid, position)
                    .is_ok()
                {
                    summary.state_mutations += 1;
                }
                return None;
            }
            for &g in &target.stored {
                if g.is_creature()
                    && map_entry
                        .map_mut()
                        .relocate_map_object_like_cpp(g, position)
                        .is_ok()
                {
                    summary.state_mutations += 1;
                }
            }
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            let same_map = dest_map_id == u32::from(map_id);
            for player_guid in players {
                if same_map {
                    let _ = map_entry
                        .map_mut()
                        .relocate_map_object_like_cpp(player_guid, position);
                }
                summary
                    .pending_teleports
                    .push(SmartScriptPendingTeleportLikeCpp {
                        player_guid,
                        map_id: dest_map_id,
                        position,
                        same_map,
                    });
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::RemoveItem {
            item_id,
            count,
            target,
        } => {
            if item_id == 0 || count == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            for player_guid in players {
                if let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid)
                    && remove_player_item_count_like_cpp(player, item_id, count) > 0
                {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::OfferQuest {
            quest_id,
            direct_add,
            target,
        } => {
            if quest_id == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            let now = unix_now();
            for player_guid in players {
                if direct_add {
                    if let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid) {
                        let quests = &mut player.gameplay_state_mut().quests;
                        let already_has = quests.status_like_cpp(quest_id).is_some()
                            || quests.rewarded_quest_ids_like_cpp().contains(&quest_id);
                        if !already_has {
                            quests.add_active_status_like_cpp(
                                quest_id,
                                PlayerQuestStatusRecord {
                                    quest_id,
                                    status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                                    explored: false,
                                    accept_time_secs: now,
                                    end_time_secs: 0,
                                    objective_counts: Vec::new(),
                                    slot: 25,
                                },
                            );
                            summary.state_mutations += 1;
                        }
                    }
                } else {
                    summary.pending_player_actions.push(
                        SmartScriptPendingPlayerActionLikeCpp::OfferQuestDialog {
                            player_guid,
                            quest_id,
                            giver_guid: guid,
                        },
                    );
                }
            }
            None
        }
        SmartActionOutput::AddItem {
            item_id,
            count,
            target,
        } => {
            if item_id == 0 || count == 0 {
                return None;
            }
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            for player_guid in players {
                summary
                    .pending_player_actions
                    .push(SmartScriptPendingPlayerActionLikeCpp::AddItem {
                        player_guid,
                        item_id,
                        count,
                    });
            }
            None
        }
        SmartActionOutput::EnableTempGObj { duration, target } => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let source_pos = map_entry
                .map()
                .get_typed_creature(guid)
                .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
            let go_guids = resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target);
            let now = unix_now();
            for go_guid in go_guids {
                if let Some(go) = map_entry.map_mut().get_typed_game_object_mut(go_guid)
                    && !go.spawned_by_default()
                {
                    // C++ `GameObject::SetRespawnTime` (`GameObject.cpp:2201-2207`) updates both
                    // `m_respawnTime` and `m_respawnDelayTime` (visibility refresh stays external).
                    let respawn_time = if duration > 0 {
                        now.saturating_add(i64::from(duration))
                    } else {
                        0
                    };
                    go.set_respawn_time(respawn_time);
                    go.set_respawn_delay_time(duration);
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::PlayMovie { movie_id, target } => {
            if movie_id != 0 {
                let bytes = TriggerMovie { movie_id }.to_bytes();
                for player_guid in
                    resolve_player_targets(&target, map_id, instance_id, false, recipients)
                {
                    push_packet_to_player(player_guid, bytes.clone(), recipients, deliveries);
                }
            }
            None
        }
        SmartActionOutput::PlaySpellVisualKit {
            kit_id,
            kit_type,
            duration,
            target,
        } => {
            if kit_id != 0
                && let Some(map_entry) = map_guard.find_map(u32::from(map_id), instance_id)
            {
                for unit_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    let pos = if unit_guid.is_creature() {
                        map_entry.map().get_typed_creature(unit_guid).map(|c| c.position())
                    } else if unit_guid.is_player() {
                        map_entry
                            .map()
                            .get_typed_player(unit_guid)
                            .map(|p| p.unit().world().position())
                    } else {
                        None
                    };
                    if let Some(pos) = pos {
                        let bytes = PlaySpellVisualKit {
                            unit: unit_guid,
                            kit_record_id: kit_id,
                            kit_type,
                            duration,
                            mounted_visual: false,
                        }
                        .to_bytes();
                        broadcast_creature_packet_to_nearby_recipients(
                            pos,
                            map_id,
                            instance_id,
                            broadcast_range,
                            bytes,
                            recipients,
                            deliveries,
                        );
                    }
                }
            }
            None
        }
        SmartActionOutput::OverrideWeather {
            zone_id,
            weather_id,
            intensity,
        } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                map_entry
                    .map_mut()
                    .set_zone_weather_like_cpp(zone_id, weather_id, intensity);
                summary.state_mutations += 1;
                let bytes = Weather::new(weather_id, intensity, false).to_bytes();
                for r in recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && r.zone_id == zone_id
                    {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            registration: r.registration,
                            recipient_guid: r.guid,
                            packet_bytes: bytes.clone(),
                        });
                    }
                }
            }
            None
        }
        SmartActionOutput::SetMovementSpeed {
            move_type,
            speed,
            target,
        } => {
            let idx = move_type as usize;
            if let Some(&base_speed) = BASE_MOVE_SPEED.get(idx)
                && base_speed > 0.0
                && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
            {
                let rate = (speed / base_speed).max(0.01_f32);
                for unit_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    if unit_guid.is_creature()
                        && map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(unit_guid, |c| {
                                c.unit_mut().set_speed_rate_at_like_cpp(idx, rate)
                            })
                            .unwrap_or(false)
                    {
                        summary.state_mutations += 1;
                    }
                }
            }
            None
        }
        SmartActionOutput::SetIngamePhaseId {
            phase_id,
            apply,
            target,
        } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let mut mutated = false;
                let targets = if matches!(
                    target.target_type,
                    SmartTargetType::ClosestGameObject
                        | SmartTargetType::GameObjectGuid
                        | SmartTargetType::GameObjectRange
                ) {
                    let source_pos = map_entry
                        .map()
                        .get_typed_creature(guid)
                        .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
                    resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target)
                } else {
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                };
                for target_guid in targets {
                    let update_ps = |ps: &mut wow_entities::PhaseShift| -> bool {
                        if apply {
                            ps.insert(phase_id);
                            true
                        } else {
                            ps.remove_phase_like_cpp(phase_id)
                        }
                    };
                    if target_guid.is_creature() {
                        if map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(target_guid, |c| {
                                update_ps(c.unit_mut().world_mut().phase_shift_mut())
                            })
                            .unwrap_or(false)
                        {
                            mutated = true;
                        }
                    } else if target_guid.is_game_object() {
                        if let Some(go) = map_entry.map_mut().get_typed_game_object_mut(target_guid)
                            && update_ps(go.world_mut().phase_shift_mut())
                        {
                            mutated = true;
                        }
                    } else if target_guid.is_player()
                        && let Some(p) = map_entry.map_mut().get_typed_player_mut(target_guid)
                        && update_ps(p.unit_mut().world_mut().phase_shift_mut())
                    {
                        mutated = true;
                    }
                }
                if mutated {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::SetHealthRegen { enabled, target } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                for unit_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    if unit_guid.is_creature()
                        && map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(unit_guid, |c| {
                                c.set_regenerate_health(enabled);
                                true
                            })
                            .unwrap_or(false)
                    {
                        summary.state_mutations += 1;
                    }
                }
            }
            None
        }
        SmartActionOutput::RespawnBySpawnId {
            spawn_type,
            spawn_id,
        } => {
            if let Some(object_type) = u8::try_from(spawn_type)
                .ok()
                .and_then(SpawnObjectType::from_raw)
                && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                && map_entry
                    .map_mut()
                    .respawn_store_like_cpp_mut()
                    .respawn_by_spawn_id_like_cpp(object_type, u64::from(spawn_id), unix_now())
            {
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::PlayCinematic {
            cinematic_id,
            target,
        } => {
            if cinematic_id != 0 {
                let bytes = TriggerCinematic {
                    cinematic_id,
                    conversation_guid: ObjectGuid::EMPTY,
                }
                .to_bytes();
                for player_guid in
                    resolve_player_targets(&target, map_id, instance_id, false, recipients)
                {
                    push_packet_to_player(player_guid, bytes.clone(), recipients, deliveries);
                }
            }
            None
        }
        SmartActionOutput::OverrideLight {
            zone_id,
            area_light_id,
            override_light_id,
            transition_ms,
        } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                map_entry.map_mut().set_zone_override_light_like_cpp(
                    zone_id,
                    area_light_id,
                    override_light_id,
                    transition_ms,
                );
                summary.state_mutations += 1;
                let bytes = OverrideLight {
                    area_light_id: area_light_id as i32,
                    override_light_id: override_light_id as i32,
                    transition_milliseconds: transition_ms as i32,
                }
                .to_bytes();
                for r in recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && r.zone_id == zone_id
                    {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            registration: r.registration,
                            recipient_guid: r.guid,
                            packet_bytes: bytes.clone(),
                        });
                    }
                }
            }
            None
        }
        other => Some(other),
    }
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_go_and_world_actions.rs"]
mod tests;
