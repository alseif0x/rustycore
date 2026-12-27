// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Represented transmog-set, kill-credit, spell-charge and raid-marker effects
//! (#1363 slice 9d), from the World `session/spell_effects/{effects,effects_power,effects_progress}.rs`
//! and `session/spell_state/catalog.rs`.

use super::SpellEffectHostLikeCpp;
use tracing::debug;
use wow_core::ObjectGuid;
use wow_packet::packets::spell::SpellTargetData;
use wow_world_core::entity_update_bridge::player_values_update_to_update_object;

pub fn apply_learn_transmog_set_effect_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    transmog_set_id: i32,
) {
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    if target_guid != player_guid {
        return;
    }

    let Ok(transmog_set_id) = u32::try_from(transmog_set_id) else {
        return;
    };
    let Some(update) = host.add_transmog_set_like_cpp(transmog_set_id) else {
        return;
    };
    if let Some(packet) = player_values_update_to_update_object(
        player_guid,
        host.core().player_map_id_like_cpp(),
        &update,
    ) {
        host.send_packet(&packet);
    }
}

pub async fn apply_kill_credit_effect_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    target_guid: ObjectGuid,
    creature_entry: i32,
    group_reward_like_cpp: bool,
) -> Result<(), &'static str> {
    let player_guid = host.player_guid().ok_or("No player GUID")?;
    if target_guid != player_guid {
        return Ok(());
    }

    let Ok(creature_entry) = u32::try_from(creature_entry) else {
        debug!(
            account = host.core().account_id,
            "Skipping represented kill-credit spell effect with negative MiscValue"
        );
        return Ok(());
    };
    if creature_entry == 0 {
        return Ok(());
    }

    if group_reward_like_cpp {
        fanout_group_kill_credit_like_cpp(host, player_guid, creature_entry);
    }
    host.on_creature_killed_with_generator_like_cpp(
        item_guid_generator,
        creature_entry,
        ObjectGuid::EMPTY,
    )
    .await;
    Ok(())
}

const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
const QUEST_OBJECTIVE_MONSTER_LIKE_CPP: u8 = 0;
const KILL_CREDIT_GROUP_XP_DISTANCE_LIKE_CPP: f32 = 74.0;

/// C++ `Spell::EffectKillCredit` -> `Player::RewardPlayerAndGroupAtEvent`
/// (`SpellEffects.cpp:4777-4787`, `Player.cpp:24842-24883`):
/// awards monster kill credit to every OTHER online same-map group member who is
/// alive (or dead without a released ghost/corpse) and either in a dungeon or
/// within `CONFIG_GROUP_XP_DISTANCE` (`74.0` yards). Mutates canonical players
/// under one non-nested `MapManager` lock and delivers packets strictly outside.
fn fanout_group_kill_credit_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    source_player_guid: ObjectGuid,
    creature_entry: u32,
) {
    let Some(group_guid) = host.resolved_group_guid_like_cpp() else {
        return;
    };
    let Some(map_key) = host.core().current_canonical_player_map_key_like_cpp() else {
        return;
    };
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return;
    };
    let Some(group) = host
        .core()
        .group_difficulty_access_like_cpp()
        .group_snapshot_like_cpp(group_guid)
    else {
        return;
    };
    let other_members: Vec<ObjectGuid> = group
        .members
        .into_iter()
        .filter(|&guid| guid != source_player_guid)
        .collect();
    if other_members.is_empty() {
        return;
    }

    let is_dungeon = host
        .hub_ref()
        .catalogs
        .maps
        .store
        .as_deref()
        .and_then(|store| store.get(map_key.map_id))
        .is_some_and(|entry| entry.is_dungeon());
    let quest_store = host.hub_ref().catalogs.quests.store.clone();

    let mut queued_packets: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    if let Ok(mut guard) = manager.lock()
        && let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id)
    {
        let map = managed.map_mut();
        let Some(source_pos) = map
            .get_typed_player(source_player_guid)
            .map(|p| p.unit().world().position())
        else {
            return;
        };

        let eligible_members: Vec<ObjectGuid> = other_members
            .into_iter()
            .filter(|&member_guid| {
                let Some(member) = map.get_typed_player(member_guid) else {
                    return false;
                };
                // C++ `Player.cpp:24862`: `if (player->IsAlive() || !player->GetCorpse())`
                let alive_or_unreleased = member.unit().is_alive()
                    || !member
                        .has_player_flag(wow_world_core::session::PLAYER_FLAGS_GHOST_LIKE_CPP);
                if !alive_or_unreleased {
                    return false;
                }
                if is_dungeon {
                    return true;
                }
                let pos = member.unit().world().position();
                let dx = pos.x - source_pos.x;
                let dy = pos.y - source_pos.y;
                let dz = pos.z - source_pos.z;
                (dx * dx + dy * dy + dz * dz).sqrt() <= KILL_CREDIT_GROUP_XP_DISTANCE_LIKE_CPP
            })
            .collect();

        use wow_packet::ServerPacket;
        use wow_packet::packets::quest::{
            QuestUpdateAddCredit, QuestUpdateAddCreditSimple, QuestUpdateComplete,
        };
        for member_guid in eligible_members {
            let Some(member) = map.get_typed_player_mut(member_guid) else {
                continue;
            };
            let active_quests: Vec<u32> = member
                .gameplay_state()
                .quests
                .statuses_like_cpp()
                .iter()
                .filter_map(|(&qid, record)| {
                    (record.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP).then_some(qid)
                })
                .collect();

            if let Some(quest_store) = quest_store.as_deref() {
                for quest_id in active_quests {
                    let Some(template) = quest_store.get(quest_id) else {
                        continue;
                    };
                    let mut counts = member
                        .gameplay_state()
                        .quests
                        .objective_counts_by_quest_like_cpp()
                        .iter()
                        .find(|(qid, _)| *qid == quest_id)
                        .map(|(_, v)| v.clone())
                        .or_else(|| {
                            member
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
                            queued_packets.push((
                                member_guid,
                                QuestUpdateAddCredit {
                                    victim_guid: ObjectGuid::EMPTY,
                                    quest_id,
                                    object_id: obj.object_id,
                                    count: counts[slot].clamp(0, i32::from(u16::MAX)) as u16,
                                    required: required.clamp(0, i32::from(u16::MAX)) as u16,
                                    objective_type: QUEST_OBJECTIVE_MONSTER_LIKE_CPP,
                                }
                                .to_bytes(),
                            ));
                        }
                    }
                    if updated {
                        let all_complete = !template.objectives.is_empty()
                            && template.objectives.iter().enumerate().all(|(idx, obj)| {
                                let slot = if obj.storage_index >= 0 {
                                    obj.storage_index as usize
                                } else {
                                    idx
                                };
                                counts.get(slot).copied().unwrap_or(0) >= obj.amount.max(0)
                            });
                        if let Some(record) = member
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(quest_id)
                        {
                            record.objective_counts = counts.clone();
                            if all_complete {
                                record.status = QUEST_STATUS_COMPLETE_LIKE_CPP;
                            }
                        }
                        member
                            .gameplay_state_mut()
                            .quests
                            .set_objective_counts_for_quest_like_cpp(quest_id, counts);
                        if all_complete {
                            queued_packets
                                .push((member_guid, QuestUpdateComplete { quest_id }.to_bytes()));
                        }
                    }
                }
            } else {
                for quest_id in active_quests {
                    queued_packets.push((
                        member_guid,
                        QuestUpdateAddCreditSimple {
                            quest_id,
                            object_id: creature_entry as i32,
                            objective_type: QUEST_OBJECTIVE_MONSTER_LIKE_CPP,
                        }
                        .to_bytes(),
                    ));
                }
            }
        }
    }

    for (member_guid, bytes) in queued_packets {
        let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
            host.core(),
            member_guid,
            bytes,
        );
    }
}

/// C++ `Spell::EffectModifySpellCharges` (`SpellEffects.cpp:5896-5903`,
/// `SpellHistory.cpp:852-861, 986-998`).
///
/// Restores one consumed charge per positive `damage` step on
/// `effectInfo->MiscValue` and emits `SMSG_SET_SPELL_CHARGES` (`0x2C26`)
/// strictly outside any map lock for each restored charge.
pub fn apply_modify_spell_charges_effect_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    damage: i32,
    charge_category_id: i32,
    target_guid: ObjectGuid,
) -> u32 {
    let Some(player_guid) = host.player_guid() else {
        return 0;
    };
    if target_guid != player_guid || damage <= 0 {
        return 0;
    }
    let Ok(charge_category_id) = u32::try_from(charge_category_id) else {
        return 0;
    };
    if charge_category_id == 0 {
        return 0;
    }

    let snapshots: Vec<(u8, u32)> = if host.core().player_handle_like_cpp.is_some() {
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                let history = &mut player.unit_mut().subsystems_mut().spells.history;
                let mut out = Vec::new();
                for _ in 0..damage {
                    if history.restore_charge(charge_category_id) {
                        let now_ms = history
                            .charges
                            .get(&charge_category_id)
                            .and_then(std::collections::VecDeque::front)
                            .map_or(0, |front| {
                                crate::session::spell_state::catalog::charge_clock_now_ms_like_cpp(
                                    front.recharge_end_ms,
                                )
                            });
                        out.push(
                            history.charge_packet_snapshot_like_cpp(charge_category_id, now_ms),
                        );
                    }
                }
                out
            })
            .unwrap_or_default()
    } else {
        let mut out = Vec::new();
        for _ in 0..damage {
            let (state, mut hub) = host.split_spell_state_mut();
            if let Some(snapshot) = state
                .restore_represented_character_spell_charge_with_snapshot_like_cpp(
                    &mut hub,
                    charge_category_id,
                )
            {
                out.push(snapshot);
            }
        }
        out
    };

    for &(consumed_charges, next_recovery_time) in &snapshots {
        host.send_packet(&wow_packet::packets::spell::SetSpellCharges {
            category: charge_category_id as i32,
            next_recovery_time,
            consumed_charges,
            charge_mod_rate: 1.0,
            is_pet: false,
        });
    }

    snapshots.len() as u32
}

/// C++ `Spell::EffectChangeRaidMarker`.
///
/// Represented boundary: current in-memory HOME group only. This mirrors
/// `Group::AddRaidMarker` storage and `SMSG_RAID_MARKERS_CHANGED` fanout to
/// connected represented members. Full DB persistence, instance/original
/// group category routing and `CMSG_CLEAR_RAID_MARKER` remain group-runtime
/// follow-ups.
pub fn apply_change_raid_marker_effect_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    damage: i32,
    target_data: &SpellTargetData,
) -> bool {
    let Some(player_guid) = host.player_guid() else {
        return false;
    };
    let Some(destination) = target_data.dst_location.as_ref() else {
        return false;
    };
    let Some(group_guid) = host.resolved_group_guid_like_cpp() else {
        return false;
    };
    let Some(group_registry) = host.core().group_registry().cloned() else {
        return false;
    };

    let outcome = match group_registry.add_raid_marker_transition_like_cpp(
        group_guid,
        player_guid,
        damage as u8,
        u32::from(host.core().player_map_id_like_cpp()),
        destination.position,
        destination.transport,
    ) {
        Ok(outcome) => outcome,
        Err(_) => return false,
    };
    let packet_bytes_and_members = {
        let group = outcome.group;
        use wow_packet::ServerPacket;
        let packet = wow_packet::packets::party::RaidMarkersChanged {
            party_index: group.group_category_like_cpp(),
            active_markers: group.active_raid_markers_mask_like_cpp(),
            raid_markers: group
                .raid_marker_list_like_cpp()
                .into_iter()
                .map(|marker| wow_packet::packets::party::RaidMarker {
                    transport_guid: marker.transport_guid,
                    map_id: marker.map_id,
                    position: marker.position,
                })
                .collect(),
        }
        .to_bytes();
        (packet, group.members)
    };

    let (packet_bytes, members) = packet_bytes_and_members;
    let mut sent_to_self_via_registry = false;
    if let Some(registry) = host.core().player_registry().cloned() {
        for member_guid in members {
            let Some(member) = registry.group_presence(member_guid) else {
                continue;
            };
            if member_guid == player_guid {
                sent_to_self_via_registry = true;
            }
            let _ = registry.try_send_current_packet(member.registration, packet_bytes.clone());
        }
    }
    if !sent_to_self_via_registry {
        host.send_raw_packet(&packet_bytes);
    }
    true
}
