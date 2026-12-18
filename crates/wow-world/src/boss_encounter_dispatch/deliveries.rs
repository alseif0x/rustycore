// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI instance-event drains and criteria/achievement delivery helpers,
//! split from `boss_encounter_dispatch.rs` (`L15` / `L18` / `#48`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};

use wow_core::ObjectGuid;
use wow_data::progression_rewards::QuestMoneyRewardStore;
use wow_data::quest::QuestStore;
use wow_data::quest_xp::QuestXpStore;
use wow_data::{
    DifficultyStore, DungeonEncounterStore, LfgDungeonStoreLikeCpp, MapDifficultyStore, MapStore,
    SpellStore,
};
use wow_instances::{InstanceLockMgr, combat_resurrection_charge_interval_like_cpp};
use wow_packet::ServerPacket;
use wow_packet::packets::instance::{BossKill, InstanceEncounterEnd, InstanceEncounterStart};
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, AuraInfoLikeCpp, AuraUpdate, CriteriaDeleted,
    CriteriaUpdate, EarnedAchievement,
};
use wow_packet::packets::spell::ClearCooldowns;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP, ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaProgressModeLikeCpp,
    CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp, SharedCanonicalMapManager,
};
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp,
    SmartScriptInstanceDataEventLikeCpp, SmartScriptTriggeredGameEventLikeCpp,
};
use wow_world_instances::lfg_manager::{
    LfgQueueManagerLikeCpp, active_global_lfg_run_group_for_player_like_cpp,
};
use wow_world_instances::{
    instance_script_apply_smart_inst_data_with_door_guids_like_cpp,
    instance_script_award_criteria_on_map_like_cpp,
    instance_script_initialize_combat_resurrections_like_cpp,
    instance_script_register_for_map_like_cpp,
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
) -> (
    Vec<(u16, u32, ObjectGuid, bool)>,
    Vec<(u16, u32, u32)>,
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
            if let Some(enc_id) = completed_enc.filter(|&id| id != 0) {
                completed.push((ev.map_id, ev.instance_id, enc_id));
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
#[allow(clippy::too_many_arguments)]
pub(super) fn process_completed_encounters_like_cpp(
    manager: &SharedCanonicalMapManager,
    completed: &[(u16, u32, u32)],
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    config: &BossEncounterPostLifecycleConfigLikeCpp,
    lfg_group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    virtual_realm: u32,
    listen_range_say: f32,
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
                    manager,
                    Some(catalog),
                    recipients,
                    &awarded,
                    virtual_realm,
                    listen_range_say,
                    now_secs,
                    deliveries,
                );
            }
        }

        push_boss_kill_deliveries_like_cpp(recipients, &[(map_id, instance_id, enc_id)], deliveries);

        if let Some(lfg_ctx) = config.lfg.as_ref()
            && !players.is_empty()
        {
            // Prefer canonical `GroupRegistry` LFG group; fall back to `LfgQueueManagerLikeCpp`'s
            // active run until full `LFGMgr::MakeNewGroup` registers `GROUP_FLAG_LFG_LIKE_CPP`
            // groups in `GroupRegistry`. Executed strictly outside `MapManager` lock.
            let lfg_group_guid = players
                .iter()
                .find_map(|&pg| lfg_group_for_player(pg))
                .or_else(|| {
                    if let Some(override_mgr) = lfg_ctx.lfg_manager_override.as_ref() {
                        override_mgr.lock().ok().and_then(|mgr| {
                            players
                                .iter()
                                .find_map(|&pg| mgr.active_run_group_guid_for_player_like_cpp(pg))
                        })
                    } else {
                        players
                            .iter()
                            .find_map(|&pg| active_global_lfg_run_group_for_player_like_cpp(pg))
                    }
                });
            if let Some(group_guid) = lfg_group_guid {
                let mut queued_realm: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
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
                                &[enc_id],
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
                            &[enc_id],
                            lfg_ctx.max_player_level,
                            now_i64,
                            &mut buffer_send,
                        ))
                    };
                    if let Some(catalog) = catalog
                        && let Some(summary) = outcome.and_then(|o| o.summary)
                    {
                        for (pg, strangers) in summary.heroic_stranger_credits {
                            if strangers == 0 {
                                continue;
                            }
                            let Some(player) = map_entry.map_mut().get_typed_player_mut(pg) else {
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
                            if !res.criteria_updated.is_empty() || !res.achievements_earned.is_empty()
                            {
                                stranger_awarded.push((pg, res));
                            }
                        }
                    }
                }
                if !stranger_awarded.is_empty() {
                    push_encounter_achievement_deliveries_like_cpp(
                        manager,
                        catalog,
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

/// C++ `SpellAuraInterruptFlags2::EndOfEncounter | EndOfDungeonEncounter` (`SpellDefines.h:123, 138`).
const END_OF_DUNGEON_ENCOUNTER_AURA_FLAGS2_LIKE_CPP: u32 = 0x0000_0200 | 0x0100_0000;
/// C++ `SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END` (`SharedDefines.h:814`).
const SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END_LIKE_CPP: u32 = 0x0000_2000;

/// C++ `Unit::AtEndOfEncounter(EncounterType::DungeonEncounter)` (`Unit.cpp:534-553`,
/// `InstanceScript.cpp:424, 449`): removes `EndOfEncounter` / `EndOfDungeonEncounter` auras and
/// resets cooldowns carrying `SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END` for every player on
/// each ended `(map_id, instance_id)`. Emits `SMSG_AURA_UPDATE` and `SMSG_CLEAR_COOLDOWNS`
/// (`CONNECTION_TYPE_INSTANCE`) strictly after dropping `MapManager`.
pub(super) fn apply_at_end_of_encounter_like_cpp(
    manager: &SharedCanonicalMapManager,
    ended_encounters: &[(u16, u32)],
    spell_store: Option<&SpellStore>,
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
                let mut visible_slots: Vec<u8> = player
                    .unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .filter(|a| {
                        a.aura_interrupt_flags2 & END_OF_DUNGEON_ENCOUNTER_AURA_FLAGS2_LIKE_CPP != 0
                    })
                    .map(|a| a.slot)
                    .collect();
                visible_slots.sort_unstable();
                let mut cleared_slots = Vec::new();
                for slot in visible_slots {
                    if player.remove_player_visible_aura_like_cpp(slot).is_some() {
                        cleared_slots.push(slot);
                    }
                }
                let applied_refs: Vec<_> = player
                    .unit()
                    .subsystems()
                    .auras
                    .aura_interrupt_flags
                    .iter()
                    .filter(|&(_, &(_, f2))| f2 & END_OF_DUNGEON_ENCOUNTER_AURA_FLAGS2_LIKE_CPP != 0)
                    .map(|(&aref, _)| aref)
                    .collect();
                for aref in applied_refs {
                    let _ = player.unit_mut().subsystems_mut().auras.remove_applied(aref);
                }
                if !cleared_slots.is_empty() {
                    buffered.push((
                        pg,
                        AuraUpdate {
                            unit_guid: pg,
                            update_all: false,
                            auras: cleared_slots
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
                if let Some(store) = spell_store {
                    let mut cd_ids: Vec<u32> = player
                        .unit()
                        .subsystems()
                        .spells
                        .history
                        .cooldowns
                        .keys()
                        .copied()
                        .filter(|&id| {
                            store.has_attribute10_like_cpp(
                                id as i32,
                                SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END_LIKE_CPP,
                            )
                        })
                        .collect();
                    cd_ids.sort_unstable();
                    let mut cleared_ids = Vec::new();
                    for id in cd_ids {
                        if player.unit_mut().subsystems_mut().spells.history.clear_cooldown(id) {
                            cleared_ids.push(id as i32);
                        }
                    }
                    if !cleared_ids.is_empty() {
                        buffered.push((
                            pg,
                            ClearCooldowns {
                                spell_ids: cleared_ids,
                                is_pet: false,
                            }
                            .to_bytes(),
                        ));
                    }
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
/// 908-950`): snapshots player counts under one short `MapManager` lock, initializes
/// `CombatResurrectionTracker(1, interval)` under `INSTANCE_SCRIPT_REGISTRY` (never nested; skipped
/// if the same instance also ended in the same tick), and queues `SMSG_INSTANCE_ENCOUNTER_START`
/// (`0x27B6`, `CONNECTION_TYPE_INSTANCE`, `max = 9`).
pub(super) fn process_started_encounters_like_cpp(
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
    let counts: Vec<(u16, u32, u32)> = if let Ok(map_guard) = manager.lock() {
        unique
            .iter()
            .map(|&(map_id, instance_id)| {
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

/// C++ `PlayerAchievementMgr::SendAchievementEarned` (`AchievementMgr.cpp:608-664`) for
/// `SMSG_CRITERIA_UPDATE` (earner-only) and `SMSG_ACHIEVEMENT_EARNED` (`0x2643`, instance):
/// skips `ACHIEVEMENT_FLAG_HIDDEN`, restricts `ACHIEVEMENT_FLAG_TRACKING_FLAG` to the earner,
/// and otherwise broadcasts `SMSG_ACHIEVEMENT_EARNED` to in-world same-map/instance, same-phase
/// players within 2D `listen_range_say`. (`CHAT_MSG_ACHIEVEMENT`, `CHAT_MSG_GUILD_ACHIEVEMENT`,
/// `SMSG_BROADCAST_ACHIEVEMENT`, and per-receiver timezone offsets remain deferred.)
#[allow(clippy::too_many_arguments)]
pub(super) fn push_encounter_achievement_deliveries_like_cpp(
    manager: &SharedCanonicalMapManager,
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    awarded: &[(
        ObjectGuid,
        wow_world_core::session::AchievementCriteriaUpdateOutcomeLikeCpp,
    )],
    virtual_realm: u32,
    listen_range_say: f32,
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let packed_date = wow_core::time::pack_session_wow_time(now_secs as i64, 0);
    let max_dist_sq = listen_range_say.max(0.0) * listen_range_say.max(0.0);
    let needs_phase_snapshot = awarded.iter().any(|(_, outcome)| {
        outcome.achievements_earned.iter().any(|&id| {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(id));
            flags & (ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP | ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP)
                == 0
        })
    });
    let phase_shifts: HashMap<ObjectGuid, wow_entities::PhaseShift> = if needs_phase_snapshot {
        let map_keys: HashSet<(u16, u32)> = awarded
            .iter()
            .filter_map(|(pg, _)| {
                recipients
                    .iter()
                    .find(|r| r.guid == *pg && r.is_in_world)
                    .map(|r| (r.map_id, r.instance_id))
            })
            .collect();
        let mut out = HashMap::new();
        if let Ok(map_guard) = manager.lock() {
            for (map_id, instance_id) in map_keys {
                let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id) else {
                    continue;
                };
                for r in recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && let Some(player) = entry.map().get_typed_player(r.guid)
                    {
                        out.insert(r.guid, player.unit().world().phase_shift().clone());
                    }
                }
            }
        }
        out
    } else {
        HashMap::new()
    };

    for (player_guid, outcome) in awarded {
        let Some(earner) = recipients.iter().find(|r| r.guid == *player_guid && r.is_in_world)
        else {
            continue;
        };
        for &(criteria_id, quantity) in &outcome.criteria_updated {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: *player_guid,
                registration: earner.registration,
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
        let earner_phase = phase_shifts.get(player_guid);
        for &achievement_id in &outcome.achievements_earned {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(achievement_id));
            if flags & ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP != 0 {
                continue;
            }
            let bytes = AchievementEarned(EarnedAchievement {
                id: achievement_id,
                packed_date,
                owner: *player_guid,
                realm: virtual_realm,
            })
            .to_bytes();
            if flags & ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP != 0 {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: *player_guid,
                    registration: earner.registration,
                    packet_bytes: bytes,
                    realm: false,
                });
                continue;
            }
            for r in recipients {
                if !r.is_in_world || r.map_id != earner.map_id || r.instance_id != earner.instance_id
                {
                    continue;
                }
                let in_range_and_phase = if r.guid == *player_guid {
                    true
                } else {
                    let dx = r.position.x - earner.position.x;
                    let dy = r.position.y - earner.position.y;
                    (dx * dx + dy * dy) <= max_dist_sq
                        && earner_phase.zip(phase_shifts.get(&r.guid)).is_some_and(
                            |(ep, rp)| rp.can_see(ep),
                        )
                };
                if in_range_and_phase {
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
