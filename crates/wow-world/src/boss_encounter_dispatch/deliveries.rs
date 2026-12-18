// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI instance-event drains and criteria/achievement delivery helpers,
//! split from `boss_encounter_dispatch.rs` (`L15` / `L18` / `#48`).

use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::instance::BossKill;
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, CriteriaDeleted, CriteriaUpdate, EarnedAchievement,
};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    SharedCanonicalMapManager,
};
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp,
    SmartScriptInstanceDataEventLikeCpp, SmartScriptTriggeredGameEventLikeCpp,
};
use wow_world_instances::{
    instance_script_apply_smart_inst_data_with_door_guids_like_cpp,
    instance_script_award_criteria_on_map_like_cpp,
    instance_script_award_encounter_achievements_on_map_like_cpp,
    instance_script_register_for_map_like_cpp, instance_script_set_guid_data_like_cpp,
    instance_script_trigger_game_event_like_cpp,
};

pub(super) fn drain_smart_triggered_game_events_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    events: &[SmartScriptTriggeredGameEventLikeCpp],
    timed_failed: &mut Vec<(ObjectGuid, u32)>,
    timed_started: &mut Vec<(ObjectGuid, u32)>,
    player_game_events: &mut Vec<(u16, u32, u32, Vec<ObjectGuid>)>,
) {
    if events.is_empty() {
        return;
    }
    let catalog = catalogs.criteria_tree_catalog.as_deref();
    let prepared: Vec<(u16, u32, u32, Option<ObjectGuid>, Vec<ObjectGuid>)> = events
        .iter()
        .filter(|ev| ev.event_id != 0 && (ev.instance_id != 0 || ev.source_guid.is_some_and(|g| g.is_player())))
        .map(|ev| {
            let players = if ev.source_guid.is_none() {
                manager
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.find_map(u32::from(ev.map_id), ev.instance_id).map(|m| {
                            m.map()
                                .typed_combat_unit_guids_like_cpp()
                                .into_iter()
                                .filter(ObjectGuid::is_player)
                                .collect()
                        })
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            (ev.map_id, ev.instance_id, ev.event_id, ev.source_guid, players)
        })
        .collect();
    for (map_id, instance_id, event_id, source_guid, players) in prepared {
        if instance_id != 0 {
            let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
            if let Some(outcome) = instance_script_trigger_game_event_like_cpp(
                map_id,
                instance_id,
                event_id,
                source_guid,
                &players,
                catalog,
            ) {
                timed_failed.extend(outcome.failed_criteria);
                timed_started.extend(outcome.started_criteria);
            }
        }
        // C++ `GameEventSender.cpp:47-63`: `PlayerTriggerGameEvent` fires unconditionally for
        // player sources (or every instance player when `source_guid == None`), outside `INSTANCE_SCRIPT_REGISTRY`.
        let criteria_players = match source_guid {
            Some(g) if g.is_player() => vec![g],
            Some(_) => Vec::new(),
            None if instance_id != 0 => players,
            None => Vec::new(),
        };
        if !criteria_players.is_empty() {
            player_game_events.push((map_id, instance_id, event_id, criteria_players));
        }
    }
}

/// Apply `SMART_ACTION_SET_INST_DATA` (`guid.is_none()`) and `SMART_ACTION_SET_INST_DATA64`
/// (`guid.is_some()`, ephemeral `guid_data`) strictly outside `MapManager` lock.
pub(super) fn drain_smart_instance_data_events_like_cpp(
    events: &[SmartScriptInstanceDataEventLikeCpp],
) -> (Vec<(u16, u32, ObjectGuid, bool)>, Vec<(u16, u32, u32)>) {
    let mut door_updates = Vec::new();
    let mut completed = Vec::new();
    for ev in events {
        if ev.instance_id == 0 {
            continue;
        }
        let _ = instance_script_register_for_map_like_cpp(ev.map_id, ev.instance_id);
        if let Some(target_guid) = ev.guid {
            let _ = instance_script_set_guid_data_like_cpp(
                ev.map_id,
                ev.instance_id,
                ev.field,
                target_guid,
            );
            continue;
        }
        if let Some((doors, completed_enc)) =
            instance_script_apply_smart_inst_data_with_door_guids_like_cpp(
                ev.map_id,
                ev.instance_id,
                ev.field,
                ev.data,
                ev.is_boss_state,
            )
        {
            for (go_guid, is_open) in doors {
                door_updates.push((ev.map_id, ev.instance_id, go_guid, is_open));
            }
            if let Some(enc_id) = completed_enc.filter(|&id| id != 0) {
                completed.push((ev.map_id, ev.instance_id, enc_id));
            }
        }
    }
    (door_updates, completed)
}

pub(super) fn award_completed_encounters_like_cpp(
    manager: &SharedCanonicalMapManager,
    completed: &[(u16, u32, u32)],
    catalog: &wow_world_core::session::CriteriaTreeCatalogLikeCpp,
    now_secs: u64,
) -> Vec<(
    ObjectGuid,
    wow_world_core::session::AchievementCriteriaUpdateOutcomeLikeCpp,
)> {
    let Ok(mut map_guard) = manager.lock() else {
        return Vec::new();
    };
    let mut awarded = Vec::new();
    for &(map_id, instance_id, enc_id) in completed {
        if instance_id == 0 || enc_id == 0 {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
            continue;
        };
        let players: Vec<ObjectGuid> = map_entry
            .map()
            .typed_combat_unit_guids_like_cpp()
            .into_iter()
            .filter(ObjectGuid::is_player)
            .collect();
        if players.is_empty() {
            continue;
        }
        awarded.extend(instance_script_award_encounter_achievements_on_map_like_cpp(
            map_entry.map_mut(),
            &players,
            catalog,
            enc_id,
            now_secs,
        ));
    }
    awarded
}

/// Evaluate `CriteriaTypeLikeCpp::PlayerTriggerGameEvent` (`73`) under one short `MapManager`
/// lock (strictly after releasing `INSTANCE_SCRIPT_REGISTRY`).
pub(super) fn award_player_triggered_game_events_like_cpp(
    manager: &SharedCanonicalMapManager,
    events: &[(u16, u32, u32, Vec<ObjectGuid>)],
    catalog: &CriteriaTreeCatalogLikeCpp,
    now_secs: u64,
) -> Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> {
    let Ok(mut map_guard) = manager.lock() else {
        return Vec::new();
    };
    let mut awarded = Vec::new();
    for (map_id, instance_id, event_id, players) in events {
        if *event_id == 0 || players.is_empty() {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(*map_id), *instance_id) else {
            continue;
        };
        awarded.extend(instance_script_award_criteria_on_map_like_cpp(
            map_entry.map_mut(),
            players,
            catalog,
            CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
            *event_id,
            now_secs,
        ));
    }
    awarded
}

/// Encode `SMSG_BOSS_KILL` (`0x2951`, `InstanceScript.cpp:855-861`, `CONNECTION_TYPE_INSTANCE`)
/// for every online in-world player on `(map_id, instance_id)` regardless of achievement awards.
pub(super) fn push_boss_kill_deliveries_like_cpp(
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    completed: &[(u16, u32, u32)],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    for &(map_id, instance_id, dungeon_encounter_id) in completed {
        if instance_id == 0 || dungeon_encounter_id == 0 {
            continue;
        }
        let bytes = BossKill {
            dungeon_encounter_id,
        }
        .to_bytes();
        for r in recipients {
            if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration,
                    packet_bytes: bytes.clone(),
                });
            }
        }
    }
}

pub(super) fn push_encounter_achievement_deliveries_like_cpp(
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    awarded: &[(
        ObjectGuid,
        wow_world_core::session::AchievementCriteriaUpdateOutcomeLikeCpp,
    )],
    virtual_realm: u32,
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let packed_date = wow_core::time::pack_session_wow_time(now_secs as i64, 0);
    for (player_guid, outcome) in awarded {
        let Some(r) = recipients.iter().find(|r| r.guid == *player_guid && r.is_in_world) else {
            continue;
        };
        for &(criteria_id, quantity) in &outcome.criteria_updated {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: *player_guid,
                registration: r.registration,
                packet_bytes: CriteriaUpdate(AchievementProgress {
                    id: criteria_id,
                    quantity,
                    player: *player_guid,
                    packed_date,
                })
                .to_bytes(),
            });
        }
        for &achievement_id in &outcome.achievements_earned {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: *player_guid,
                registration: r.registration,
                packet_bytes: AchievementEarned(EarnedAchievement {
                    id: achievement_id,
                    packed_date,
                    owner: *player_guid,
                    realm: virtual_realm,
                })
                .to_bytes(),
            });
        }
    }
}

/// Encode `SMSG_CRITERIA_DELETED` (`0x26e7`) and `SMSG_CRITERIA_UPDATE` (`0x26e1`, `flags = 1`)
/// for matching online players (`Opcodes.cpp:1326-1327`, `CONNECTION_TYPE_INSTANCE`).
/// Boundary: uses UTC offset `0` because `PlayerCreatureTextRecipientLikeCpp` omits timezone offset.
pub(super) fn push_timed_criteria_deliveries_like_cpp(
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    timed_failed: &[(ObjectGuid, u32)],
    timed_started: &[(ObjectGuid, u32)],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    for &(player_guid, criteria_id) in timed_failed {
        if let Some(r) = recipients.iter().find(|r| r.guid == player_guid && r.is_in_world) {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: player_guid,
                registration: r.registration,
                packet_bytes: CriteriaDeleted { criteria_id }.to_bytes(),
            });
        }
    }
    if timed_started.is_empty() {
        return;
    }
    let packed_date = wow_core::time::pack_session_wow_time(unix_now().max(0), 0);
    for &(player_guid, criteria_id) in timed_started {
        if let Some(r) = recipients.iter().find(|r| r.guid == player_guid && r.is_in_world) {
            let progress = AchievementProgress {
                id: criteria_id,
                quantity: 0,
                player: player_guid,
                packed_date,
            };
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: player_guid,
                registration: r.registration,
                packet_bytes: CriteriaUpdate::to_timed_bytes_like_cpp(progress, 1, 0),
            });
        }
    }
}
