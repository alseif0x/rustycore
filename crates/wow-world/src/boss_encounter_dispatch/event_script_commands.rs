// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.131 remaining `Map::ScriptsProcess` command implementations
//! (`MapScripts.cpp:465-478, 540-588, 851-882`, `L15` / `#48`):
//! - `SCRIPT_COMMAND_TELEPORT_TO` (`6`)
//! - `SCRIPT_COMMAND_KILL_CREDIT` (`8`)
//! - `SCRIPT_COMMAND_RESPAWN_GAMEOBJECT` (`9`)
//! - `SCRIPT_COMMAND_CLOSE_GOSSIP` (`33`)
//! - `SCRIPT_COMMAND_MOVEMENT` (`35`)

use wow_core::{ObjectGuid, Position};
use wow_data::EventScriptStepLikeCpp;
use wow_entities::{
    GAMEOBJECT_TYPE_BUTTON, GAMEOBJECT_TYPE_DOOR, GAMEOBJECT_TYPE_FISHING_NODE,
    GAMEOBJECT_TYPE_TRAP, LootState, MovementGeneratorType,
};
use wow_map::ManagedMap;
use wow_packet::ServerPacket;
use wow_packet::packets::gossip::GossipComplete;
use wow_packet::packets::quest::{QuestUpdateAddCredit, QuestUpdateAddCreditSimple};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_creature::{CreatureTextCatalogsLikeCpp, load_creature_waypoint_path_like_cpp};

use super::event_scripts::QueuedEventScriptPacketLikeCpp;

const SF_TELEPORT_USE_CREATURE_LIKE_CPP: u32 = 0x1;
const SF_KILLCREDIT_REWARD_GROUP_LIKE_CPP: u32 = 0x1;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
const QUEST_OBJECTIVE_MONSTER_LIKE_CPP: u8 = 0;
const KILL_CREDIT_GROUP_RANGE_LIKE_CPP: f32 = 74.0;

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
            && map_entry.map_mut().relocate_map_object_like_cpp(cg, dest).is_ok()
            && !dirty_maps.contains(&(map_id, instance_id))
        {
            dirty_maps.push((map_id, instance_id));
        }
    } else if step.datalong == u32::from(map_id)
        && let Some(pg) = target_guid
            .filter(ObjectGuid::is_player)
            .or_else(|| source_guid.filter(ObjectGuid::is_player))
        && map_entry.map_mut().relocate_map_object_like_cpp(pg, dest).is_ok()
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
