// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI instance-event drains and criteria/achievement delivery helpers,
//! split from `boss_encounter_dispatch.rs` (`L15` / `L18` / `#48`).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, RwLock};

use wow_core::ObjectGuid;
use wow_data::progression_rewards::QuestMoneyRewardStore;
use wow_data::quest::QuestStore;
use wow_data::quest_xp::QuestXpStore;
use wow_data::{
    BroadcastTextLocaleStoreLikeCpp, BroadcastTextStore, DifficultyStore, DungeonEncounterStore,
    LfgDungeonStoreLikeCpp, MapDifficultyStore, MapStore, SpellStore,
};
use wow_instances::{InstanceLockMgr, combat_resurrection_charge_interval_like_cpp};
use wow_packet::ServerPacket;
use wow_packet::packets::instance::{
    BossKill, InstanceEncounterEnd, InstanceEncounterGainCombatResurrectionCharge,
    InstanceEncounterStart,
};
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::quest::{QuestGiverQuestDetails, QuestObjectiveSimple};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaProgressModeLikeCpp,
    CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp, SharedCanonicalMapManager,
    apply_at_end_of_encounter_to_player_like_cpp, apply_at_start_of_encounter_to_player_like_cpp,
    global_guild_achievement_registry_like_cpp,
};
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp, SmartScriptInstanceDataEventLikeCpp,
    SmartScriptPendingPlayerActionLikeCpp, SmartScriptTriggeredGameEventLikeCpp,
};
use wow_world_instances::lfg_manager::LfgQueueManagerLikeCpp;
use wow_world_instances::{
    instance_script_advance_combat_resurrections_like_cpp,
    instance_script_apply_smart_inst_data_with_door_guids_like_cpp,
    instance_script_award_criteria_on_map_like_cpp,
    instance_script_grant_due_combat_resurrections_like_cpp,
    instance_script_initialize_combat_resurrections_like_cpp,
    instance_script_register_for_map_like_cpp, instance_script_set_guid_data_like_cpp,
    instance_script_trigger_game_event_like_cpp, on_dungeon_encounter_done_on_map_like_cpp,
    player_is_locked_to_dungeon_encounter_with_stores_like_cpp,
    try_reward_global_lfg_on_encounter_done_like_cpp,
};

use super::achievements::{
    push_encounter_achievement_deliveries_like_cpp, push_guild_criteria_event_deliveries_like_cpp,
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
    pub guild_registry: Option<Arc<wow_social::guild::GuildRegistry>>,
    pub arena_persistence: Option<Arc<dyn wow_persistence::ArenaTeamPersistencePortLikeCpp>>,
}

pub(super) fn drain_smart_triggered_game_events_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    events: &[SmartScriptTriggeredGameEventLikeCpp],
    timed_failed: &mut Vec<(ObjectGuid, u32)>,
    timed_started: &mut Vec<(ObjectGuid, u32)>,
    player_game_events: &mut Vec<(u16, u32, u32, Vec<ObjectGuid>)>,
    event_dispatches: &mut Vec<super::event_scripts::TriggeredGameEventDispatchLikeCpp>,
) {
    if events.is_empty() {
        return;
    }
    let catalog = catalogs.criteria_tree_catalog.as_deref();
    let prepared: Vec<(
        u16,
        u32,
        u32,
        Option<ObjectGuid>,
        Option<ObjectGuid>,
        Vec<ObjectGuid>,
    )> = events
        .iter()
        .filter(|ev| ev.event_id != 0)
        .map(|ev| {
            let players = manager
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
                .unwrap_or_default();
            (
                ev.map_id,
                ev.instance_id,
                ev.event_id,
                ev.source_guid,
                ev.target_guid,
                players,
            )
        })
        .collect();
    for (map_id, instance_id, event_id, source_guid, target_guid, players) in prepared {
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
        event_dispatches.push(super::event_scripts::TriggeredGameEventDispatchLikeCpp {
            map_id,
            instance_id,
            event_id,
            source_guid,
            target_guid,
            players: players.clone(),
        });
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
) -> (
    Vec<(u16, u32, ObjectGuid, bool)>,
    Vec<(u16, u32, [u32; 4])>,
    Vec<(u16, u32)>,
    Vec<(u16, u32)>,
) {
    let mut door_updates = Vec::new();
    let mut completed = Vec::new();
    let mut ended = Vec::new();
    let mut started = Vec::new();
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
        if let Some((doors, completed_enc, is_ended, is_started)) =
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
            if completed_enc.iter().any(|&id| id != 0) {
                completed.push((ev.map_id, ev.instance_id, completed_enc));
            }
            if is_ended {
                ended.push((ev.map_id, ev.instance_id));
            }
            if is_started {
                started.push((ev.map_id, ev.instance_id));
            }
        }
    }
    (door_updates, completed, ended, started)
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
fn select_primary_dungeon_encounter_id_like_cpp(
    enc_ids: [u32; 4],
    difficulty_id: u32,
    store: Option<&DungeonEncounterStore>,
) -> u32 {
    if let Some(store) = store
        && let Some(matched) = enc_ids.iter().copied().find(|&id| {
            id != 0
                && store.get(id).is_some_and(|e| {
                    e.difficulty_id == 0 || e.difficulty_id == difficulty_id as i32
                })
        })
    {
        return matched;
    }
    enc_ids.iter().copied().find(|&id| id != 0).unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn process_completed_encounters_like_cpp(
    manager: &SharedCanonicalMapManager,
    completed: &[(u16, u32, [u32; 4])],
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    broadcast_texts: Option<&BroadcastTextStore>,
    broadcast_text_locales: Option<&BroadcastTextLocaleStoreLikeCpp>,
    config: &BossEncounterPostLifecycleConfigLikeCpp,
    lfg_group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    virtual_realm: u32,
    listen_range_say: f32,
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let enc_store = config
        .encounter_lock
        .as_ref()
        .map(|lock| lock.dungeon_encounter_store.as_ref());
    for &(map_id, instance_id, enc_ids) in completed {
        let fallback_enc_id = enc_ids.iter().copied().find(|&id| id != 0).unwrap_or(0);
        if instance_id == 0 || fallback_enc_id == 0 {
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
            push_boss_kill_deliveries_like_cpp(
                recipients,
                &[(map_id, instance_id, fallback_enc_id)],
                deliveries,
            );
            continue;
        };
        let enc_id = select_primary_dungeon_encounter_id_like_cpp(
            enc_ids,
            u32::from(difficulty_id),
            enc_store,
        );
        let lfg_enc_ids: Vec<u32> = enc_ids.into_iter().filter(|&id| id != 0).collect();

        if let Some(catalog) = catalog
            && catalog.criteria_count() > 0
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
                    manager,
                    Some(catalog),
                    broadcast_texts,
                    broadcast_text_locales,
                    config.guild_registry.as_deref(),
                    recipients,
                    &awarded,
                    virtual_realm,
                    listen_range_say,
                    now_secs,
                    deliveries,
                );
            }
            push_guild_criteria_event_deliveries_like_cpp(
                catalog,
                config.guild_registry.as_deref(),
                global_guild_achievement_registry_like_cpp(),
                recipients,
                &players,
                CriteriaTypeLikeCpp::DefeatDungeonEncounter,
                enc_id,
                now_secs,
                deliveries,
            );
        }

        push_boss_kill_deliveries_like_cpp(
            recipients,
            &[(map_id, instance_id, enc_id)],
            deliveries,
        );

        if let Some(lfg_ctx) = config.lfg.as_ref()
            && !players.is_empty()
        {
            // Canonical `GroupRegistry` LFG group lookup (populated by `handle_df_proposal_response`
            // / `LFGMgr::MakeNewGroup`). Executed strictly outside `MapManager` lock.
            let lfg_group_guid = players.iter().find_map(|&pg| lfg_group_for_player(pg));
            if let Some(group_guid) = lfg_group_guid {
                let mut queued_realm: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
                let mut cleared_cooldown_auras: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
                let mut buffer_send = |pg: ObjectGuid, bytes: Vec<u8>| {
                    queued_realm.push((pg, bytes));
                    true
                };
                let mut stranger_awarded = Vec::new();
                let now_i64 = now_secs.min(i64::MAX as u64) as i64;
                if let Ok(mut map_guard) = manager.lock()
                    && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                {
                    let outcome = if let Some(override_mgr) = lfg_ctx.lfg_manager_override.as_ref()
                    {
                        override_mgr.lock().ok().map(|mut mgr| {
                            on_dungeon_encounter_done_on_map_like_cpp(
                                map_entry.map_mut(),
                                &mut mgr,
                                &lfg_ctx.lfg_dungeon_store,
                                &lfg_ctx.quest_store,
                                lfg_ctx.quest_money_reward_store.as_deref(),
                                lfg_ctx.quest_xp_store.as_deref(),
                                group_guid,
                                &lfg_enc_ids,
                                lfg_ctx.max_player_level,
                                now_i64,
                                &mut buffer_send,
                            )
                        })
                    } else {
                        Some(try_reward_global_lfg_on_encounter_done_like_cpp(
                            map_entry.map_mut(),
                            &lfg_ctx.lfg_dungeon_store,
                            &lfg_ctx.quest_store,
                            lfg_ctx.quest_money_reward_store.as_deref(),
                            lfg_ctx.quest_xp_store.as_deref(),
                            group_guid,
                            &lfg_enc_ids,
                            lfg_ctx.max_player_level,
                            now_i64,
                            &mut buffer_send,
                        ))
                    };
                    if let Some(summary) = outcome.and_then(|o| o.summary) {
                        for (pg, slots) in summary.cleared_cooldown_aura_slots {
                            cleared_cooldown_auras.push((
                                pg,
                                AuraUpdate {
                                    unit_guid: pg,
                                    update_all: false,
                                    auras: slots
                                        .into_iter()
                                        .map(|slot| AuraInfoLikeCpp {
                                            slot,
                                            aura_data: None,
                                        })
                                        .collect(),
                                }
                                .to_bytes(),
                            ));
                        }
                        if let Some(catalog) = catalog {
                            for (pg, strangers) in summary.heroic_stranger_credits {
                                if strangers == 0 {
                                    continue;
                                }
                                let Some(player) = map_entry.map_mut().get_typed_player_mut(pg)
                                else {
                                    continue;
                                };
                                let race = player.unit().data().race;
                                let is_alliance = matches!(
                                    race,
                                    x if x == wow_constants::Race::Human as u8
                                        || x == wow_constants::Race::Dwarf as u8
                                        || x == wow_constants::Race::NightElf as u8
                                        || x == wow_constants::Race::Gnome as u8
                                        || x == wow_constants::Race::Draenei as u8
                                );
                                let res = catalog.evaluate_event_on_player_like_cpp(
                                    player,
                                    CriteriaTypeLikeCpp::CompletedLFGDungeonWithStrangers,
                                    0,
                                    u64::from(strangers),
                                    CriteriaProgressModeLikeCpp::Accumulate,
                                    is_alliance,
                                    now_secs,
                                );
                                if !res.criteria_updated.is_empty()
                                    || !res.achievements_earned.is_empty()
                                {
                                    stranger_awarded.push((pg, res));
                                }
                            }
                        }
                    }
                }
                for (pg, packet_bytes) in cleared_cooldown_auras {
                    if let Some(r) = recipients.iter().find(|r| r.guid == pg && r.is_in_world) {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: pg,
                            registration: r.registration,
                            packet_bytes,
                            realm: false,
                        });
                    }
                }
                if !stranger_awarded.is_empty() {
                    push_encounter_achievement_deliveries_like_cpp(
                        manager,
                        catalog,
                        broadcast_texts,
                        broadcast_text_locales,
                        config.guild_registry.as_deref(),
                        recipients,
                        &stranger_awarded,
                        virtual_realm,
                        listen_range_say,
                        now_secs,
                        deliveries,
                    );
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

/// C++ `Unit::AtEndOfEncounter(EncounterType::DungeonEncounter)` (`Unit.cpp:534-553`,
/// `InstanceScript.cpp:424, 449`): delegates per-player cleanup to shared
/// `apply_at_end_of_encounter_to_player_like_cpp` (`is_dungeon_encounter = true`), emitting
/// `SMSG_AURA_UPDATE`, `SMSG_CANCEL_SCENE`, and `SMSG_CLEAR_COOLDOWNS`
/// (`CONNECTION_TYPE_INSTANCE`) strictly after dropping `MapManager`.
pub(super) fn apply_at_end_of_encounter_like_cpp(
    manager: &SharedCanonicalMapManager,
    ended_encounters: &[(u16, u32)],
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
    let mut buffered: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    if let Ok(mut map_guard) = manager.lock() {
        for &(map_id, instance_id) in ended_encounters {
            if instance_id == 0 || !seen.insert((map_id, instance_id)) {
                continue;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            let map_difficulty = map_entry.difficulty();
            let players: Vec<ObjectGuid> = map_entry
                .map()
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(ObjectGuid::is_player)
                .collect();
            for pg in players {
                let Some(player) = map_entry.map_mut().get_typed_player_mut(pg) else {
                    continue;
                };
                for bytes in apply_at_end_of_encounter_to_player_like_cpp(
                    player,
                    true,
                    0,
                    map_difficulty,
                    spell_store,
                    difficulty_store,
                ) {
                    buffered.push((pg, bytes));
                }
            }
        }
    }
    for (pg, packet_bytes) in buffered {
        if let Some(r) = recipients.iter().find(|r| r.guid == pg && r.is_in_world) {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: pg,
                registration: r.registration,
                packet_bytes,
                realm: false,
            });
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

/// C++ `InstanceScript::SetBossState` (`case IN_PROGRESS:`, `InstanceScript.cpp:405-416, 838-847,
/// 908-950`): snapshots player counts and runs `Unit::AtStartOfEncounter(DungeonEncounter)` under
/// one short `MapManager` lock, initializes `CombatResurrectionTracker(1, interval)` outside it,
/// and queues `SMSG_INSTANCE_ENCOUNTER_START` (`0x27B6`) plus buffered `AuraUpdate`/`CancelScene`.
pub(super) fn process_started_encounters_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    started: &[(u16, u32)],
    ended: &[(u16, u32)],
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
    let unique: Vec<(u16, u32)> = started
        .iter()
        .copied()
        .filter(|&(m, i)| i != 0 && seen.insert((m, i)))
        .collect();
    if unique.is_empty() {
        return;
    }
    let mut buffered: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    let counts: Vec<(u16, u32, u32)> = if let Ok(mut map_guard) = manager.lock() {
        unique
            .iter()
            .map(|&(map_id, instance_id)| {
                let Some(entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    return (map_id, instance_id, 0);
                };
                let map_difficulty = entry.difficulty();
                let players: Vec<ObjectGuid> = entry
                    .map()
                    .typed_combat_unit_guids_like_cpp()
                    .into_iter()
                    .filter(ObjectGuid::is_player)
                    .collect();
                for &pg in &players {
                    if let Some(player) = entry.map_mut().get_typed_player_mut(pg) {
                        let out = apply_at_start_of_encounter_to_player_like_cpp(
                            player,
                            true,
                            map_difficulty,
                            catalogs.spell_store.as_deref(),
                            catalogs.difficulty_store.as_deref(),
                        );
                        buffered.extend(out.packets.into_iter().map(|b| (pg, b)));
                    }
                }
                (map_id, instance_id, players.len() as u32)
            })
            .collect()
    } else {
        unique.into_iter().map(|(m, i)| (m, i, 0)).collect()
    };
    for (map_id, instance_id, player_count) in counts {
        let interval = combat_resurrection_charge_interval_like_cpp(player_count);
        if !ended.contains(&(map_id, instance_id)) {
            let _ = instance_script_initialize_combat_resurrections_like_cpp(
                map_id,
                instance_id,
                1,
                interval,
            );
        }
        let bytes = InstanceEncounterStart {
            in_combat_res_count: 1,
            max_in_combat_res_count: 9,
            combat_res_charge_recovery: interval,
            next_combat_res_charge_time: interval,
            in_progress: true,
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
    for (pg, packet_bytes) in buffered {
        if let Some(r) = recipients.iter().find(|r| r.guid == pg && r.is_in_world) {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: pg,
                registration: r.registration,
                packet_bytes,
                realm: false,
            });
        }
    }
}

/// C++ `InstanceScript::SendEncounterEnd` (`SMSG_INSTANCE_ENCOUNTER_END`, `0x27BA`,
/// `InstanceScript.cpp:423, 433, 849-853`, `CONNECTION_TYPE_INSTANCE`): queued before
/// `process_completed_encounters_like_cpp` and `apply_at_end_of_encounter_like_cpp`.
pub(super) fn push_instance_encounter_end_deliveries_like_cpp(
    ended: &[(u16, u32)],
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
    let bytes = InstanceEncounterEnd.to_bytes();
    for &(map_id, instance_id) in ended {
        if instance_id == 0 || !seen.insert((map_id, instance_id)) {
            continue;
        }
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

/// Non-nesting combat-resurrection recharge tick (`InstanceScript::UpdateCombatResurrection`,
/// `InstanceScript.cpp:897-927`, `Map.cpp:2923-2924`). Skips both `MapManager` and recipient
/// snapshotting whenever no started timer expires in `diff_ms`.
pub(super) fn tick_combat_resurrections_like_cpp<'a>(
    manager: &SharedCanonicalMapManager,
    diff_ms: u32,
    get_recipients: impl FnOnce() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let due = instance_script_advance_combat_resurrections_like_cpp(diff_ms);
    if due.is_empty() {
        return;
    }
    let with_counts: Vec<(u16, u32, u32)> = if let Ok(map_guard) = manager.lock() {
        due.into_iter()
            .map(|(map_id, instance_id)| {
                let count = map_guard
                    .find_map(u32::from(map_id), instance_id)
                    .map_or(0, |entry| {
                        entry
                            .map()
                            .typed_combat_unit_guids_like_cpp()
                            .into_iter()
                            .filter(ObjectGuid::is_player)
                            .count() as u32
                    });
                (map_id, instance_id, count)
            })
            .collect()
    } else {
        due.into_iter().map(|(m, i)| (m, i, 0)).collect()
    };
    let granted = instance_script_grant_due_combat_resurrections_like_cpp(diff_ms, &with_counts);
    if granted.is_empty() {
        return;
    }
    let recipients = get_recipients();
    for (map_id, instance_id, charges, recovery_ms) in granted {
        let bytes = InstanceEncounterGainCombatResurrectionCharge {
            in_combat_res_count: i32::from(charges),
            combat_res_charge_recovery: recovery_ms,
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

/// Drain bounded SmartAI player actions (`SmartScriptPendingPlayerActionLikeCpp`) without adding
/// `SessionCommand` variants (`L7` / `#48`):
/// - `OfferQuestDialog`: checks active/rewarded quest state on canonical `Player` under one short
///   `MapManager` lock and emits `SMSG_QUEST_GIVER_QUEST_DETAILS` (`0x2A92`, `realm: false`).
/// - `ActivateTaxi`: launches `activate_taxi_path_on_player_like_cpp` on canonical `Player` using
///   `catalogs.taxi_network_catalog` and emits `UpdateObject` VALUES delta + `MonsterMove` outside lock.
/// - `AddItem`: delegates to `grant_item_to_player_like_cpp` (`Player::AddItem` partial-store,
///   `pushed = true`, `created = false`) and routes `SMSG_ITEM_PUSH_RESULT` /
///   `SMSG_INVENTORY_CHANGE_FAILURE` on `CONNECTION_TYPE_REALM` (`realm: true`).
pub(super) fn drain_smart_pending_player_actions_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    actions: &[SmartScriptPendingPlayerActionLikeCpp],
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if actions.is_empty() || recipients.is_empty() {
        return;
    }
    let mut queued: Vec<(ObjectGuid, Vec<u8>, bool)> = Vec::new();
    if let Ok(mut map_guard) = manager.lock() {
        for action in actions {
            match *action {
                SmartScriptPendingPlayerActionLikeCpp::OfferQuestDialog {
                    player_guid,
                    quest_id,
                    giver_guid,
                } => {
                    let Some(quest) = catalogs
                        .quest_store
                        .as_deref()
                        .and_then(|s| s.get(quest_id))
                    else {
                        continue;
                    };
                    let Some(r) = recipients
                        .iter()
                        .find(|r| r.guid == player_guid && r.is_in_world)
                    else {
                        continue;
                    };
                    let eligible = map_guard
                        .find_map(u32::from(r.map_id), r.instance_id)
                        .and_then(|entry| entry.map().get_typed_player(player_guid))
                        .is_some_and(|player| {
                            let qs = &player.gameplay_state().quests;
                            qs.status_like_cpp(quest_id).is_none()
                                && !qs.rewarded_quest_ids_like_cpp().contains(&quest_id)
                        });
                    if !eligible {
                        continue;
                    }
                    let objectives: Vec<QuestObjectiveSimple> = quest
                        .objectives
                        .iter()
                        .map(|obj| QuestObjectiveSimple {
                            id: obj.id,
                            object_id: obj.object_id,
                            amount: obj.amount,
                            obj_type: obj.obj_type,
                        })
                        .collect();
                    let pkt = QuestGiverQuestDetails {
                        giver_guid,
                        giver_creature_id: giver_guid.entry() as i32,
                        quest_id: quest.id,
                        quest_flags: [quest.flags, quest.flags_ex, quest.flags_ex2],
                        suggested_party_members: quest.suggested_group_num,
                        objectives,
                        rewards: wow_world_quest::represented_quest_rewards_block_like_cpp(quest),
                        title: quest.log_title.clone(),
                        description: quest.quest_description.clone(),
                        log_description: quest.log_description.clone(),
                        auto_launched: false,
                    };
                    queued.push((player_guid, pkt.to_bytes(), false));
                }
                SmartScriptPendingPlayerActionLikeCpp::ActivateTaxi {
                    player_guid,
                    taxi_path_id,
                } => {
                    let Some(taxi_catalog) = catalogs.taxi_network_catalog.as_deref() else {
                        continue;
                    };
                    let Some(r) = recipients
                        .iter()
                        .find(|r| r.guid == player_guid && r.is_in_world)
                    else {
                        continue;
                    };
                    let Some(map_entry) =
                        map_guard.find_map_mut(u32::from(r.map_id), r.instance_id)
                    else {
                        continue;
                    };
                    let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid) else {
                        continue;
                    };
                    if let Some((values_bytes, move_bytes)) =
                        wow_world_entities::activate_taxi_path_on_player_like_cpp(
                            player,
                            taxi_path_id,
                            taxi_catalog,
                        )
                    {
                        if let Some(vb) = values_bytes {
                            queued.push((player_guid, vb, false));
                        }
                        queued.push((player_guid, move_bytes, false));
                    }
                }
                SmartScriptPendingPlayerActionLikeCpp::AddItem {
                    player_guid,
                    item_id,
                    count,
                } => {
                    let Some(r) = recipients
                        .iter()
                        .find(|r| r.guid == player_guid && r.is_in_world)
                    else {
                        continue;
                    };
                    let Some(map_entry) =
                        map_guard.find_map_mut(u32::from(r.map_id), r.instance_id)
                    else {
                        continue;
                    };
                    let Some(player) = map_entry.map_mut().get_typed_player_mut(player_guid) else {
                        continue;
                    };
                    if let Some(bytes) = super::event_script_commands::grant_item_to_player_like_cpp(
                        catalogs,
                        player,
                        player_guid,
                        item_id,
                        count,
                        true,
                        false,
                        true,
                    ) {
                        queued.push((player_guid, bytes, true));
                    }
                }
            }
        }
    }
    for (player_guid, packet_bytes, realm) in queued {
        if let Some(r) = recipients
            .iter()
            .find(|r| r.guid == player_guid && r.is_in_world)
        {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: player_guid,
                registration: r.registration,
                packet_bytes,
                realm,
            });
        }
    }
}
