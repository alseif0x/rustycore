// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI instance-event drains and criteria/achievement delivery helpers,
//! split from `boss_encounter_dispatch.rs` (`L15` / `L18` / `#48`).

use std::sync::{Arc, Mutex, RwLock};

use wow_core::ObjectGuid;
use wow_data::progression_rewards::QuestMoneyRewardStore;
use wow_data::quest::QuestStore;
use wow_data::quest_xp::QuestXpStore;
use wow_data::{
    DifficultyStore, DungeonEncounterStore, LfgDungeonStoreLikeCpp, MapDifficultyStore, MapStore,
};
use wow_instances::InstanceLockMgr;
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
use wow_world_instances::lfg_manager::LfgQueueManagerLikeCpp;
use wow_world_instances::{
    instance_script_apply_smart_inst_data_with_door_guids_like_cpp,
    instance_script_award_criteria_on_map_like_cpp, instance_script_register_for_map_like_cpp,
    instance_script_set_guid_data_like_cpp, instance_script_trigger_game_event_like_cpp,
    on_dungeon_encounter_done_on_map_like_cpp,
    player_is_locked_to_dungeon_encounter_with_stores_like_cpp,
    try_reward_global_lfg_on_encounter_done_like_cpp,
};

/// Optional encounter-lock authority used by `DefeatDungeonEncounterWhileElegibleForLoot` (`97`,
/// `InstanceScript.cpp:435-439`, `Player.cpp:20725-20736`).
#[derive(Clone)]
pub struct BossEncounterLockContextLikeCpp {
    pub instance_lock_mgr: Arc<RwLock<InstanceLockMgr>>,
    pub dungeon_encounter_store: Arc<DungeonEncounterStore>,
    pub map_store: Arc<MapStore>,
    pub map_difficulty_store: Arc<MapDifficultyStore>,
    pub difficulty_store: Arc<DifficultyStore>,
}

/// Optional LFG context used by `InstanceScript::UpdateLfgEncounterState` (`InstanceScript.cpp:444,
/// 863-882`). When `lfg_manager_override` is `None`, delegates to `GLOBAL_LFG_MANAGER`.
#[derive(Clone)]
pub struct BossEncounterLfgContextLikeCpp {
    pub lfg_dungeon_store: Arc<LfgDungeonStoreLikeCpp>,
    pub quest_store: Arc<QuestStore>,
    pub quest_money_reward_store: Option<Arc<QuestMoneyRewardStore>>,
    pub quest_xp_store: Option<Arc<QuestXpStore>>,
    pub max_player_level: u8,
    pub lfg_manager_override: Option<Arc<Mutex<LfgQueueManagerLikeCpp>>>,
}

/// Optional authorities supplied by `world-server` (or tests) to
/// [`super::boss_encounter_post_lifecycle_hook_like_cpp`].
#[derive(Clone, Default)]
pub struct BossEncounterPostLifecycleConfigLikeCpp {
    pub encounter_lock: Option<BossEncounterLockContextLikeCpp>,
    pub lfg: Option<BossEncounterLfgContextLikeCpp>,
}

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

/// Process newly completed dungeon encounters in C++ `InstanceScript::SetBossState` (`case DONE:`)
/// order (`InstanceScript.cpp:435-444, 863-882`):
/// 1. `DefeatDungeonEncounterWhileEligibleForLoot` (`97`) for players unlocked in `InstanceLockMgr`.
/// 2. `DefeatDungeonEncounter` (`165`) for all players on the map.
/// 3. `SMSG_BOSS_KILL` (`0x2951`, `CONNECTION_TYPE_INSTANCE`) regardless of catalog/awards.
/// 4. LFG `OnDungeonEncounterDone` for the first LFG-group player on the map (`SMSG_LFG_PLAYER_REWARD`
///    queued with `realm: true` for `CONNECTION_TYPE_REALM` delivery outside all locks).
///
/// Lock discipline: never nests `MapManager` with `instance_lock_mgr` or `group_registry`, and
/// buffers all packets until every lock is released.
#[allow(clippy::too_many_arguments)]
pub(super) fn process_completed_encounters_like_cpp(
    manager: &SharedCanonicalMapManager,
    completed: &[(u16, u32, u32)],
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    config: &BossEncounterPostLifecycleConfigLikeCpp,
    lfg_group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    virtual_realm: u32,
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    for &(map_id, instance_id, enc_id) in completed {
        if instance_id == 0 || enc_id == 0 {
            continue;
        }
        let snapshot = manager.lock().ok().and_then(|map_guard| {
            let map_entry = map_guard.find_map(u32::from(map_id), instance_id)?;
            let players: Vec<ObjectGuid> = map_entry
                .map()
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(ObjectGuid::is_player)
                .collect();
            Some((map_entry.difficulty(), players))
        });
        let Some((difficulty_id, players)) = snapshot else {
            push_boss_kill_deliveries_like_cpp(recipients, &[(map_id, instance_id, enc_id)], deliveries);
            continue;
        };

        if let Some(catalog) = catalog
            && !players.is_empty()
        {
            // Read `instance_lock_mgr` strictly outside `MapManager`; fail-closed (`Some(false)` only).
            let eligible_players: Vec<ObjectGuid> = if let Some(lock_ctx) =
                config.encounter_lock.as_ref()
                && let Ok(lock_mgr) = lock_ctx.instance_lock_mgr.read()
            {
                players
                    .iter()
                    .copied()
                    .filter(|&pg| {
                        player_is_locked_to_dungeon_encounter_with_stores_like_cpp(
                            pg,
                            u32::from(map_id),
                            difficulty_id,
                            enc_id,
                            &lock_ctx.dungeon_encounter_store,
                            &lock_ctx.map_store,
                            &lock_ctx.map_difficulty_store,
                            &lock_ctx.difficulty_store,
                            &lock_mgr,
                            now_secs,
                        ) == Some(false)
                    })
                    .collect()
            } else {
                Vec::new()
            };

            let awarded = if let Ok(mut map_guard) = manager.lock()
                && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
            {
                let mut out = Vec::new();
                if !eligible_players.is_empty() {
                    out.extend(instance_script_award_criteria_on_map_like_cpp(
                        map_entry.map_mut(),
                        &eligible_players,
                        catalog,
                        CriteriaTypeLikeCpp::DefeatDungeonEncounterWhileEligibleForLoot,
                        enc_id,
                        now_secs,
                    ));
                }
                out.extend(instance_script_award_criteria_on_map_like_cpp(
                    map_entry.map_mut(),
                    &players,
                    catalog,
                    CriteriaTypeLikeCpp::DefeatDungeonEncounter,
                    enc_id,
                    now_secs,
                ));
                out
            } else {
                Vec::new()
            };
            if !awarded.is_empty() {
                push_encounter_achievement_deliveries_like_cpp(
                    recipients,
                    &awarded,
                    virtual_realm,
                    now_secs,
                    deliveries,
                );
            }
        }

        push_boss_kill_deliveries_like_cpp(recipients, &[(map_id, instance_id, enc_id)], deliveries);

        if let Some(lfg_ctx) = config.lfg.as_ref()
            && !players.is_empty()
        {
            let lfg_group_guid = players.iter().find_map(|&pg| lfg_group_for_player(pg));
            if let Some(group_guid) = lfg_group_guid {
                let mut queued_realm: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
                let mut buffer_send = |pg: ObjectGuid, bytes: Vec<u8>| {
                    queued_realm.push((pg, bytes));
                    true
                };
                let now_i64 = now_secs.min(i64::MAX as u64) as i64;
                if let Ok(mut map_guard) = manager.lock()
                    && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                {
                    if let Some(override_mgr) = lfg_ctx.lfg_manager_override.as_ref() {
                        if let Ok(mut mgr) = override_mgr.lock() {
                            let _ = on_dungeon_encounter_done_on_map_like_cpp(
                                map_entry.map_mut(),
                                &mut mgr,
                                &lfg_ctx.lfg_dungeon_store,
                                &lfg_ctx.quest_store,
                                lfg_ctx.quest_money_reward_store.as_deref(),
                                lfg_ctx.quest_xp_store.as_deref(),
                                group_guid,
                                &[enc_id],
                                lfg_ctx.max_player_level,
                                now_i64,
                                &mut buffer_send,
                            );
                        }
                    } else {
                        let _ = try_reward_global_lfg_on_encounter_done_like_cpp(
                            map_entry.map_mut(),
                            &lfg_ctx.lfg_dungeon_store,
                            &lfg_ctx.quest_store,
                            lfg_ctx.quest_money_reward_store.as_deref(),
                            lfg_ctx.quest_xp_store.as_deref(),
                            group_guid,
                            &[enc_id],
                            lfg_ctx.max_player_level,
                            now_i64,
                            &mut buffer_send,
                        );
                    }
                }
                for (pg, packet_bytes) in queued_realm {
                    if let Some(r) = recipients.iter().find(|r| r.guid == pg && r.is_in_world) {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: pg,
                            registration: r.registration,
                            packet_bytes,
                            realm: true,
                        });
                    }
                }
            }
        }
    }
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
                    realm: false,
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
                realm: false,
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
                realm: false,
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
                realm: false,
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
                realm: false,
            });
        }
    }
}
