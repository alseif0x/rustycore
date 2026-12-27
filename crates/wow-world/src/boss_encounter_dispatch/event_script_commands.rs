// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.131/P2.135 remaining `Map::ScriptsProcess` command implementations
//! (`MapScripts.cpp:465-588, 724-738, 851-882`, `L15` / `#48`):
//! - `SCRIPT_COMMAND_TELEPORT_TO` (`6`)
//! - `SCRIPT_COMMAND_QUEST_EXPLORED` (`7`)
//! - `SCRIPT_COMMAND_KILL_CREDIT` (`8`)
//! - `SCRIPT_COMMAND_RESPAWN_GAMEOBJECT` (`9`)
//! - `SCRIPT_COMMAND_CREATE_ITEM` (`17`)
//! - `SCRIPT_COMMAND_CLOSE_GOSSIP` (`33`)
//! - `SCRIPT_COMMAND_MOVEMENT` (`35`)

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

use wow_constants::{InventoryResult, ItemContext};
use wow_core::{ObjectGuid, Position};
use wow_data::EventScriptStepLikeCpp;
use wow_entities::{
    BagTemplateRef, CanStoreItemArgs, GAMEOBJECT_TYPE_BUTTON, GAMEOBJECT_TYPE_DOOR,
    GAMEOBJECT_TYPE_FISHING_NODE, GAMEOBJECT_TYPE_TRAP, INVENTORY_SLOT_BAG_0, ItemSlotRef,
    ItemStorageRef, ItemStorageTemplate, LootState, MovementGeneratorType, NULL_BAG, NULL_SLOT,
    PlayerQuestStatusSaveTypeLikeCpp, is_buyback_slot,
};
use wow_map::ManagedMap;
use wow_packet::ServerPacket;
use wow_packet::packets::gossip::GossipComplete;
use wow_packet::packets::item::{
    InventoryChangeFailure, ItemInstance, ItemPushResult, ItemPushResultDisplayType,
};
use wow_packet::packets::quest::{
    QuestGiverQuestFailed, QuestUpdateAddCredit, QuestUpdateAddCreditSimple, QuestUpdateComplete,
    QuestUpdateFailedTimer,
};
use wow_world_core::catalogs::item::item_storage_template_like_cpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_creature::{CreatureTextCatalogsLikeCpp, load_creature_waypoint_path_like_cpp};
use wow_world_inventory::{is_represented_bag_slot, make_inventory_item_object_like_cpp};

use super::event_scripts::QueuedEventScriptPacketLikeCpp;

const SF_TELEPORT_USE_CREATURE_LIKE_CPP: u32 = 0x1;
const SF_KILLCREDIT_REWARD_GROUP_LIKE_CPP: u32 = 0x1;
const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
const QUEST_STATUS_FAILED_LIKE_CPP: u8 = 5;
const QUEST_LOG_STATE_COMPLETE_LIKE_CPP: u32 = 0x0001;
const QUEST_LOG_STATE_FAIL_LIKE_CPP: u32 = 0x0002;
const QUEST_OBJECTIVE_MONSTER_LIKE_CPP: u8 = 0;
const KILL_CREDIT_GROUP_RANGE_LIKE_CPP: f32 = 74.0;

static SCRIPT_CREATED_ITEM_COUNTER_LIKE_CPP: AtomicI64 = AtomicI64::new(0x5000_0000);

/// C++ `SCRIPT_COMMAND_TELEPORT_TO` (`6`, `MapScripts.cpp:465-478`):
/// - With `SF_TELEPORT_USE_CREATURE` (`0x1`): target-or-source creature -> `NearTeleportTo`.
/// - Otherwise: target-or-source player -> same-map relocation (cross-map `TeleportTo` requires
///   a session worldport transfer and is left untouched on the map thread).
pub(super) fn execute_script_teleport_to_like_cpp(
    map_entry: &mut ManagedMap,
    map_id: u16,
    instance_id: u32,
    source_guid: Option<ObjectGuid>,
    target_guid: Option<ObjectGuid>,
    step: &EventScriptStepLikeCpp,
    dirty_maps: &mut Vec<(u16, u32)>,
) {
    let dest = Position::new(step.x, step.y, step.z, step.o);
    if (step.datalong2 & SF_TELEPORT_USE_CREATURE_LIKE_CPP) != 0 {
        if let Some(cg) = target_guid
            .filter(ObjectGuid::is_creature)
            .or_else(|| source_guid.filter(ObjectGuid::is_creature))
            && map_entry
                .map_mut()
                .relocate_map_object_like_cpp(cg, dest)
                .is_ok()
            && !dirty_maps.contains(&(map_id, instance_id))
        {
            dirty_maps.push((map_id, instance_id));
        }
    } else if step.datalong == u32::from(map_id)
        && let Some(pg) = target_guid
            .filter(ObjectGuid::is_player)
            .or_else(|| source_guid.filter(ObjectGuid::is_player))
        && map_entry
            .map_mut()
            .relocate_map_object_like_cpp(pg, dest)
            .is_ok()
        && !dirty_maps.contains(&(map_id, instance_id))
    {
        dirty_maps.push((map_id, instance_id));
    }
}

/// C++ `SCRIPT_COMMAND_KILL_CREDIT` (`8`, `MapScripts.cpp:540-550`, `Player.cpp:24842-24883`):
/// awards `KilledMonsterCredit(CreatureEntry)` to target-or-source player (or same-map group
/// members in dungeon / within `74.0` yards when `SF_KILLCREDIT_REWARD_GROUP = 0x1`).
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_script_kill_credit_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    map_entry: &mut ManagedMap,
    map_id: u16,
    instance_id: u32,
    source_guid: Option<ObjectGuid>,
    target_guid: Option<ObjectGuid>,
    step: &EventScriptStepLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    queued_packets: &mut Vec<QueuedEventScriptPacketLikeCpp>,
) {
    let creature_entry = step.datalong;
    if creature_entry == 0 {
        return;
    }
    let Some(primary_guid) = target_guid
        .filter(ObjectGuid::is_player)
        .or_else(|| source_guid.filter(ObjectGuid::is_player))
    else {
        return;
    };

    let mut credited_players = vec![primary_guid];
    if (step.datalong2 & SF_KILLCREDIT_REWARD_GROUP_LIKE_CPP) != 0
        && let Some(primary_recipient) = recipients
            .iter()
            .find(|r| r.is_in_world && r.guid == primary_guid)
        && let Some(group_guid) = primary_recipient.group_guid
    {
        let is_dungeon = catalogs
            .map_store
            .as_deref()
            .and_then(|store| store.get(u32::from(map_id)))
            .is_some_and(|entry| entry.is_dungeon());
        let primary_pos = map_entry
            .map()
            .get_typed_player(primary_guid)
            .map(|p| p.unit().world().position())
            .unwrap_or(primary_recipient.position);
        for r in recipients {
            if !r.is_in_world
                || r.guid == primary_guid
                || r.map_id != map_id
                || r.instance_id != instance_id
                || r.group_guid != Some(group_guid)
            {
                continue;
            }
            let Some(member_player) = map_entry.map().get_typed_player(r.guid) else {
                continue;
            };
            if !member_player.unit().is_alive() {
                continue;
            }
            let m_pos = member_player.unit().world().position();
            let dx = m_pos.x - primary_pos.x;
            let dy = m_pos.y - primary_pos.y;
            let dz = m_pos.z - primary_pos.z;
            let in_range = is_dungeon
                || (dx * dx + dy * dy + dz * dz).sqrt() <= KILL_CREDIT_GROUP_RANGE_LIKE_CPP;
            if in_range {
                credited_players.push(r.guid);
            }
        }
    }

    for player_guid in credited_players {
        let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid) else {
            continue;
        };
        let active_quests: Vec<u32> = player
            .gameplay_state()
            .quests
            .statuses_like_cpp()
            .iter()
            .filter_map(|(&qid, record)| {
                (record.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP).then_some(qid)
            })
            .collect();

        if let Some(quest_store) = catalogs.quest_store.as_deref() {
            for quest_id in active_quests {
                let Some(template) = quest_store.get(quest_id) else {
                    continue;
                };
                let mut counts = player
                    .gameplay_state()
                    .quests
                    .objective_counts_by_quest_like_cpp()
                    .iter()
                    .find(|(qid, _)| *qid == quest_id)
                    .map(|(_, v)| v.clone())
                    .or_else(|| {
                        player
                            .gameplay_state()
                            .quests
                            .status_like_cpp(quest_id)
                            .map(|r| r.objective_counts.clone())
                    })
                    .unwrap_or_default();
                let mut updated = false;
                for (idx, obj) in template.objectives.iter().enumerate() {
                    if obj.obj_type != QUEST_OBJECTIVE_MONSTER_LIKE_CPP
                        || obj.object_id != creature_entry as i32
                    {
                        continue;
                    }
                    let slot = if obj.storage_index >= 0 {
                        obj.storage_index as usize
                    } else {
                        idx
                    };
                    if counts.len() <= slot {
                        counts.resize(slot + 1, 0);
                    }
                    let required = obj.amount.max(0);
                    if counts[slot] < required {
                        counts[slot] = counts[slot].saturating_add(1).min(required);
                        updated = true;
                        queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
                            player_guid,
                            bytes: QuestUpdateAddCredit {
                                victim_guid: ObjectGuid::EMPTY,
                                quest_id,
                                object_id: obj.object_id,
                                count: counts[slot].clamp(0, i32::from(u16::MAX)) as u16,
                                required: required.clamp(0, i32::from(u16::MAX)) as u16,
                                objective_type: QUEST_OBJECTIVE_MONSTER_LIKE_CPP,
                            }
                            .to_bytes(),
                            realm: false,
                        });
                    }
                }
                if updated {
                    if let Some(record) = player
                        .gameplay_state_mut()
                        .quests
                        .status_mut_like_cpp(quest_id)
                    {
                        record.objective_counts = counts.clone();
                    }
                    player
                        .gameplay_state_mut()
                        .quests
                        .set_objective_counts_for_quest_like_cpp(quest_id, counts);
                }
            }
        } else {
            for quest_id in active_quests {
                queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
                    player_guid,
                    bytes: QuestUpdateAddCreditSimple {
                        quest_id,
                        object_id: creature_entry as i32,
                        objective_type: QUEST_OBJECTIVE_MONSTER_LIKE_CPP,
                    }
                    .to_bytes(),
                    realm: false,
                });
            }
        }
    }
}

/// C++ `SCRIPT_COMMAND_RESPAWN_GAMEOBJECT` (`9`, `MapScripts.cpp:552-588`,
/// `GameObject.cpp:2201-2207`): respawn an unspawned GameObject by spawn ID (`datalong`) for
/// `max(5, datalong2)` seconds, rejecting doors, buttons, traps, and fishing nodes.
pub(super) fn execute_script_respawn_gameobject_like_cpp(
    map_entry: &mut ManagedMap,
    map_id: u16,
    instance_id: u32,
    source_guid: Option<ObjectGuid>,
    step: &EventScriptStepLikeCpp,
    dirty_maps: &mut Vec<(u16, u32)>,
) {
    if step.datalong == 0 || source_guid.is_none() {
        return;
    }
    let Some(go_guid) = map_entry
        .map()
        .gameobject_spawn_id_store_guids_like_cpp(u64::from(step.datalong))
        .into_iter()
        .next()
    else {
        return;
    };
    let Some(go) = map_entry.map_mut().get_typed_game_object_mut(go_guid) else {
        return;
    };
    let go_type = u32::from(go.data().type_id as u8);
    if matches!(
        go_type,
        GAMEOBJECT_TYPE_DOOR
            | GAMEOBJECT_TYPE_BUTTON
            | GAMEOBJECT_TYPE_TRAP
            | GAMEOBJECT_TYPE_FISHING_NODE
    ) {
        return;
    }
    if !go.is_spawned_like_cpp() {
        let despawn_secs = (step.datalong2 as i32).max(5) as u32;
        go.set_loot_state(LootState::Ready, None);
        go.set_respawn_time(unix_now().saturating_add(i64::from(despawn_secs)));
        go.set_respawn_delay_time(despawn_secs);
        if !dirty_maps.contains(&(map_id, instance_id)) {
            dirty_maps.push((map_id, instance_id));
        }
    }
}

/// C++ `SCRIPT_COMMAND_CLOSE_GOSSIP` (`33`, `MapScripts.cpp:851-857`): source must be a Player;
/// emits `SMSG_GOSSIP_COMPLETE` (`0x2A97`).
pub(super) fn execute_script_close_gossip_like_cpp(
    source_guid: Option<ObjectGuid>,
    queued_packets: &mut Vec<QueuedEventScriptPacketLikeCpp>,
) {
    if let Some(player_guid) = source_guid.filter(ObjectGuid::is_player) {
        queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
            player_guid,
            bytes: GossipComplete {
                suppress_sound: false,
            }
            .to_bytes(),
            realm: false,
        });
    }
}

/// C++ `SCRIPT_COMMAND_MOVEMENT` (`35`, `MapScripts.cpp:859-882`): source must be an alive
/// Creature; resets to `Idle`, then activates `RANDOM_MOTION_TYPE` (`1`) or
/// `WAYPOINT_MOTION_TYPE` (`2`, non-repeating).
pub(super) fn execute_script_movement_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    map_entry: &mut ManagedMap,
    source_guid: Option<ObjectGuid>,
    step: &EventScriptStepLikeCpp,
) {
    let Some(cg) = source_guid.filter(ObjectGuid::is_creature) else {
        return;
    };
    let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
        if !c.is_alive() {
            return;
        }
        c.runtime_like_cpp_mut().active_random_generator = None;
        c.runtime_like_cpp_mut().active_waypoint_generator = None;
        c.set_default_movement_type_runtime_like_cpp(MovementGeneratorType::Idle);
        c.unit_mut().subsystems_mut().motion.move_idle();
        match step.datalong {
            1 => {
                c.ai_ownership_mut().wander_radius = step.datalong2 as f32;
                c.set_default_movement_type_runtime_like_cpp(MovementGeneratorType::Random);
                c.sync_runtime_motion_master_like_cpp();
            }
            2 => {
                if step.dataint > 0 {
                    let _ = load_creature_waypoint_path_like_cpp(
                        catalogs,
                        c,
                        step.dataint as u32,
                        false,
                    );
                } else {
                    c.sync_runtime_motion_master_like_cpp();
                }
            }
            _ => {
                c.sync_runtime_motion_master_like_cpp();
            }
        }
    });
}

fn is_quest_explored_world_object_like_cpp(guid: ObjectGuid) -> bool {
    guid.is_creature() || guid.is_game_object() || guid.is_player()
}

/// C++ `SCRIPT_COMMAND_QUEST_EXPLORED` (`7`, `MapScripts.cpp:480-538`,
/// `Player::AreaExploredOrEventHappens` `Player.cpp:16020-16038`,
/// `Player::FailQuest` `Player.cpp:15928-15950`):
/// requires both `source` and `target` present (preferring `target` as `Player`, else `source`
/// as `Player`, with the peer being a Creature, GameObject, or Player on the same map).
/// If `(not_creature || alive) && (distance == 0 || dist <= distance)`, marks quest explored
/// (`SMSG_QUEST_UPDATE_COMPLETE`, `realm: true`) and completes it if objectives are satisfied;
/// otherwise fails the quest (`SMSG_QUEST_UPDATE_FAILED_TIMER` if timed else
/// `SMSG_QUEST_GIVER_QUEST_FAILED(reason = 0)`, `realm: true`).
pub(super) fn execute_script_quest_explored_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    map_entry: &mut ManagedMap,
    source_guid: Option<ObjectGuid>,
    target_guid: Option<ObjectGuid>,
    step: &EventScriptStepLikeCpp,
    queued_packets: &mut Vec<QueuedEventScriptPacketLikeCpp>,
) {
    let quest_id = step.datalong;
    if quest_id == 0 {
        return;
    }
    let (Some(src), Some(dst)) = (source_guid, target_guid) else {
        return;
    };
    let (player_guid, world_guid) = if dst.is_player() {
        if !is_quest_explored_world_object_like_cpp(src) {
            return;
        }
        (dst, src)
    } else if src.is_player() {
        if !is_quest_explored_world_object_like_cpp(dst) {
            return;
        }
        (src, dst)
    } else {
        return;
    };

    let world_state = if world_guid.is_creature() {
        map_entry
            .map()
            .get_typed_creature(world_guid)
            .map(|c| (true, c.is_alive(), c.position()))
    } else if world_guid.is_game_object() {
        map_entry
            .map()
            .get_typed_game_object(world_guid)
            .map(|go| (false, true, go.world().position()))
    } else {
        map_entry
            .map()
            .get_typed_player(world_guid)
            .map(|p| (false, p.unit().is_alive(), p.unit().world().position()))
    };
    let Some((world_is_creature, world_is_alive, world_pos)) = world_state else {
        return;
    };

    let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid) else {
        return;
    };
    let p_pos = player.unit().world().position();
    let dx = p_pos.x - world_pos.x;
    let dy = p_pos.y - world_pos.y;
    let dz = p_pos.z - world_pos.z;
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let pass = (!world_is_creature || world_is_alive)
        && (step.datalong2 == 0 || dist <= step.datalong2 as f32);

    let quest_tpl = catalogs
        .quest_store
        .as_deref()
        .and_then(|s| s.get(quest_id));
    let is_turn_in = quest_tpl.is_some_and(|q| q.is_turn_in_like_cpp());

    if pass {
        let can_explore = player
            .gameplay_state()
            .quests
            .status_like_cpp(quest_id)
            .is_some_and(|s| s.status != QUEST_STATUS_FAILED_LIKE_CPP);
        if !can_explore {
            return;
        }
        let mut explored_changed = false;
        {
            let quests = &mut player.gameplay_state_mut().quests;
            if let Some(status) = quests.status_mut_like_cpp(quest_id)
                && !status.explored
            {
                status.explored = true;
                explored_changed = true;
            }
            if explored_changed && !is_turn_in {
                quests
                    .mark_status_save_like_cpp(quest_id, PlayerQuestStatusSaveTypeLikeCpp::Default);
            }
        }
        if explored_changed {
            queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
                player_guid,
                bytes: QuestUpdateComplete { quest_id }.to_bytes(),
                realm: true,
            });
        }
        let all_objectives_met = if let Some(tpl) = quest_tpl {
            let counts = player
                .gameplay_state()
                .quests
                .objective_counts_by_quest_like_cpp()
                .iter()
                .find(|(qid, _)| *qid == quest_id)
                .map(|(_, v)| v.as_slice())
                .or_else(|| {
                    player
                        .gameplay_state()
                        .quests
                        .status_like_cpp(quest_id)
                        .map(|r| r.objective_counts.as_slice())
                })
                .unwrap_or(&[]);
            tpl.objectives.iter().enumerate().all(|(idx, obj)| {
                let slot = if obj.storage_index >= 0 {
                    obj.storage_index as usize
                } else {
                    idx
                };
                counts.get(slot).copied().unwrap_or(0) >= obj.amount.max(0)
            })
        } else {
            true
        };
        if all_objectives_met {
            let mut completed_now = false;
            {
                let quests = &mut player.gameplay_state_mut().quests;
                if let Some(status) = quests.status_mut_like_cpp(quest_id)
                    && status.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP
                {
                    status.status = QUEST_STATUS_COMPLETE_LIKE_CPP;
                    completed_now = true;
                }
                if completed_now && !is_turn_in {
                    quests.mark_status_save_like_cpp(
                        quest_id,
                        PlayerQuestStatusSaveTypeLikeCpp::Default,
                    );
                }
            }
            if completed_now && let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                let _ =
                    player.set_quest_slot_state_like_cpp(slot, QUEST_LOG_STATE_COMPLETE_LIKE_CPP);
            }
        }
    } else {
        let limit_time_secs = quest_tpl.map_or(0, |q| q.limit_time_secs);
        let objectives_empty = quest_tpl.is_none_or(|q| q.objectives.is_empty());
        let eligible = player
            .gameplay_state()
            .quests
            .status_like_cpp(quest_id)
            .is_some_and(|s| {
                s.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP
                    || (s.status == QUEST_STATUS_COMPLETE_LIKE_CPP
                        && limit_time_secs != 0
                        && objectives_empty)
            });
        if !eligible {
            return;
        }
        {
            let quests = &mut player.gameplay_state_mut().quests;
            if let Some(status) = quests.status_mut_like_cpp(quest_id) {
                status.status = QUEST_STATUS_FAILED_LIKE_CPP;
                if limit_time_secs != 0 {
                    status.end_time_secs = 0;
                }
            }
            if !is_turn_in {
                quests
                    .mark_status_save_like_cpp(quest_id, PlayerQuestStatusSaveTypeLikeCpp::Default);
            }
        }
        if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
            let _ = player.set_quest_slot_state_like_cpp(slot, QUEST_LOG_STATE_FAIL_LIKE_CPP);
        }
        let fail_bytes = if limit_time_secs != 0 {
            QuestUpdateFailedTimer { quest_id }.to_bytes()
        } else {
            QuestGiverQuestFailed {
                quest_id,
                reason: InventoryResult::Ok as u32,
            }
            .to_bytes()
        };
        queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
            player_guid,
            bytes: fail_bytes,
            realm: true,
        });
    }
}

/// C++ `SCRIPT_COMMAND_CREATE_ITEM` (`17`, `MapScripts.cpp:724-738`):
/// Shared C++ item-grant helper used by both `SCRIPT_COMMAND_CREATE_ITEM` (`21`,
/// `MapScripts.cpp:542-559`: all-or-nothing, `pushed = false`, `created = true`) and
/// `SMART_ACTION_ADD_ITEM` (`56`, `SmartScript.cpp:1303-1313` -> `Player::AddItem`
/// `Player.cpp:27520-27541`: partial-store allowed, `pushed = true`, `created = false`).
///
/// Returns the serialized `SMSG_ITEM_PUSH_RESULT` or `SMSG_INVENTORY_CHANGE_FAILURE`
/// payload (both routed on `CONNECTION_TYPE_REALM` / `realm = true`).
#[allow(clippy::too_many_arguments)]
pub(super) fn grant_item_to_player_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    player: &mut wow_entities::Player,
    player_guid: ObjectGuid,
    item_entry: u32,
    amount: u32,
    pushed: bool,
    created: bool,
    allow_partial: bool,
) -> Option<Vec<u8>> {
    if item_entry == 0 || amount == 0 {
        return None;
    }

    let proto = item_storage_template_like_cpp(
        catalogs.item_store.as_ref(),
        catalogs.item_stats_store.as_ref(),
        item_entry,
    );
    let runtime_bags: Vec<(u8, ObjectGuid, u32)> = player
        .inventory_runtime_like_cpp()
        .inventory_items()
        .iter()
        .filter(|(slot, _)| is_represented_bag_slot(**slot))
        .map(|(slot, record)| (*slot, record.guid, record.entry_id))
        .collect();
    for (slot, bag_guid, entry) in runtime_bags {
        let registered = player
            .inventory()
            .bags
            .get(usize::from(slot))
            .is_some_and(Option::is_some);
        let size = item_storage_template_like_cpp(
            catalogs.item_store.as_ref(),
            catalogs.item_stats_store.as_ref(),
            entry,
        )
        .map_or(0, |t| t.container_slots);
        if !registered && size > 0 {
            let _ = player.register_bag_storage(slot, bag_guid, size);
        }
    }

    let mut dest = Vec::new();
    let outcome = {
        let runtime = player.inventory_runtime_like_cpp();
        let objects = runtime.item_objects();
        let mut positioned = Vec::new();
        let mut bags = Vec::new();
        let mut templates: HashMap<u32, ItemStorageTemplate> = HashMap::new();
        for (&slot, record) in runtime.inventory_items() {
            if is_buyback_slot(slot) {
                continue;
            }
            if let Some(item) = objects.get(&record.guid) {
                positioned.push((INVENTORY_SLOT_BAG_0, slot, item));
                if is_represented_bag_slot(slot) {
                    bags.push((slot, record.entry_id));
                }
            }
        }
        for item in objects.values() {
            if !item.container_guid().is_empty() {
                positioned.push((item.bag_slot(), item.slot(), item));
            }
        }
        for (_, _, item) in &positioned {
            let entry = item.object().entry();
            if let std::collections::hash_map::Entry::Vacant(v) = templates.entry(entry)
                && let Some(t) = item_storage_template_like_cpp(
                    catalogs.item_store.as_ref(),
                    catalogs.item_stats_store.as_ref(),
                    entry,
                )
            {
                v.insert(t);
            }
        }
        let slot_items: Vec<ItemSlotRef<'_>> = positioned
            .iter()
            .map(|(bag, slot, item)| ItemSlotRef::new(*bag, *slot, item))
            .collect();
        let stored_items: Vec<ItemStorageRef<'_>> = positioned
            .iter()
            .map(|(bag, slot, item)| {
                ItemStorageRef::new(*bag, *slot, item, templates.get(&item.object().entry()))
            })
            .collect();
        let bag_templates: Vec<BagTemplateRef<'_>> = bags
            .iter()
            .filter_map(|(slot, entry)| {
                let t = templates.get(entry)?;
                (t.container_slots > 0).then(|| BagTemplateRef::new(*slot, t))
            })
            .collect();
        player.can_store_item(
            &mut dest,
            CanStoreItemArgs {
                bag: NULL_BAG,
                slot: NULL_SLOT,
                entry: item_entry,
                count: amount,
                proto: proto.as_ref(),
                source_item: None,
                source_is_not_empty_bag: false,
                source_bop_trade_allowed_for_player: false,
                swap: false,
                limit_category: None,
                slot_items: &slot_items,
                stored_items: &stored_items,
                bag_templates: &bag_templates,
            },
        )
    };

    if (!allow_partial && outcome.result != InventoryResult::Ok) || dest.is_empty() {
        let bag_result = if outcome.result != InventoryResult::Ok {
            outcome.result
        } else {
            InventoryResult::InternalBagError
        };
        return Some(
            InventoryChangeFailure {
                bag_result,
                item: [ObjectGuid::EMPTY; 2],
                container_b_slot: 0,
                src_container: ObjectGuid::EMPTY,
                dst_container: ObjectGuid::EMPTY,
                src_slot: 0,
                level: 0,
                limit_category: proto.as_ref().map_or(0, |p| p.item_limit_category),
            }
            .to_bytes(),
        );
    }

    let realm_id = catalogs.virtual_realm.min(u32::from(u16::MAX)) as u16;
    let inv_type_u8 = proto.as_ref().map(|p| p.inventory_type as u8);
    let max_durability = catalogs
        .item_stats_store
        .as_deref()
        .and_then(|s| s.sparse_template(item_entry))
        .map_or(0, |sp| sp.max_durability);
    let mut stored_count: u32 = 0;
    let mut last_stored: Option<(u8, u8, ObjectGuid, u32)> = None;
    for pos_count in &dest {
        let bag = (pos_count.pos >> 8) as u8;
        let slot = (pos_count.pos & 0xFF) as u8;
        if let Some(existing) = player.trade_item_at_like_cpp(bag, slot) {
            let target_guid = existing.object().guid();
            let new_count = existing.count().saturating_add(pos_count.count);
            if player.trade_set_stack_count_like_cpp(target_guid, new_count) {
                stored_count = stored_count.saturating_add(pos_count.count);
                last_stored = Some((bag, slot, target_guid, new_count));
            }
        } else {
            let db_id = SCRIPT_CREATED_ITEM_COUNTER_LIKE_CPP.fetch_add(1, Ordering::Relaxed);
            let item_guid = ObjectGuid::create_item(realm_id, db_id);
            let item = make_inventory_item_object_like_cpp(
                item_guid,
                item_entry,
                player_guid,
                pos_count.count,
                max_durability,
                max_durability,
                ItemContext::None,
                slot,
                0,
            );
            if player.trade_store_item_like_cpp(item, db_id.max(0) as u64, inv_type_u8, bag, slot) {
                stored_count = stored_count.saturating_add(pos_count.count);
                last_stored = Some((bag, slot, item_guid, pos_count.count));
            }
        }
    }

    let (bag, slot, item_guid, final_stack_count) = last_stored?;
    let total_in_inventory = player
        .inventory_item_counts_like_cpp()
        .get(&item_entry)
        .copied()
        .unwrap_or(stored_count);
    // C++ `Player::SendNewItem` (`Player.cpp:13479`): `SlotInBag = (count == item->GetCount()) ? slot : -1`.
    let slot_in_bag = if final_stack_count == stored_count {
        i32::from(slot)
    } else {
        -1
    };
    Some(
        ItemPushResult {
            player_guid,
            slot: bag,
            slot_in_bag,
            item: ItemInstance {
                item_id: item_entry as i32,
                ..ItemInstance::default()
            },
            quantity: stored_count as i32,
            quantity_in_inventory: total_in_inventory as i32,
            item_guid,
            pushed,
            display_text: ItemPushResultDisplayType::Normal,
            created,
            ..ItemPushResult::default()
        }
        .to_bytes(),
    )
}

/// C++ `SCRIPT_COMMAND_CREATE_ITEM` (`21`, `MapScripts.cpp:542-559`):
/// validates storage via `Player::can_store_item`, merges partial stacks and creates/stores
/// new item stacks into canonical `PlayerInventoryRuntime`, then queues `SMSG_ITEM_PUSH_RESULT`
/// (`pushed = false`, `created = true`, `realm: true`) or `SMSG_INVENTORY_CHANGE_FAILURE`
/// (`realm: true`).
pub(super) fn execute_script_create_item_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    map_entry: &mut ManagedMap,
    source_guid: Option<ObjectGuid>,
    target_guid: Option<ObjectGuid>,
    step: &EventScriptStepLikeCpp,
    queued_packets: &mut Vec<QueuedEventScriptPacketLikeCpp>,
) {
    let item_entry = step.datalong;
    let amount = step.datalong2;
    if item_entry == 0 || amount == 0 {
        return;
    }
    let Some(player_guid) = target_guid
        .filter(ObjectGuid::is_player)
        .or_else(|| source_guid.filter(ObjectGuid::is_player))
    else {
        return;
    };
    let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid) else {
        return;
    };
    if let Some(bytes) = grant_item_to_player_like_cpp(
        catalogs,
        player,
        player_guid,
        item_entry,
        amount,
        false,
        true,
        false,
    ) {
        queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
            player_guid,
            bytes,
            realm: true,
        });
    }
}
