// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.75/P2.78 outer creature combat-loop wiring for
//! [`ActiveBossEncounterRegistryLikeCpp`] (`L15` / `#48`).
//!
//! Wraps [`wow_world_creature::run_admitted_creature_combat_phases_with_native_death`] and
//! [`wow_world_creature::deliver_admitted_creature_lifecycle_talks_like_cpp`] in `wow-world`
//! (0 new `Cargo.toml` edges, 0 `session/mod.rs` lines added):
//! - Drives engage, tick, evade, and death transitions against
//!   [`global_active_boss_encounter_registry_like_cpp`] across all 119 concrete WotLK bosses.
//! - Queues non-`SetInstanceBossState` actions into `wow-world-instances`'s capped FIFO buffer
//!   (shared with session-side spell pulls in `wow-world-application/src/creature_damage.rs`).
//! - Persists deduplicated newly `Done` `(map_id, instance_id)` entries asynchronously via
//!   [`persist_instance_script_state_like_cpp`] with zero locks held across `.await`.
//! - Drains queued `Talk` and `CastSpell` actions during lifecycle delivery via
//!   [`creature_ai_talk_like_cpp`] and [`execute_smart_pending_casts_like_cpp`] (reusing
//!   `catalogs.spell_store`).
//!
//! **Lock discipline:** never holds `MapManager`, `GLOBAL_ACTIVE_BOSS_ENCOUNTERS`, and
//! `INSTANCE_SCRIPT_REGISTRY` at the same time, and never holds any lock across `.await` or
//! packet delivery.
//!
//! **Recorded boundaries:**
//! - `SummonCreature` reuses [`summon_temporary_creature_like_cpp`] (applying `CreatureTemplate`
//!   stats/display/flags when `catalogs.summon_templates` is wired, `1000` HP fallback otherwise;
//!   no `UpdateObject` create packet yet) while tracking spawned GUIDs in
//!   the boss's [`wow_ai::SummonListLikeCpp`] and removing them via
//!   [`remove_canonical_creature_map_object_on_locked_map_like_cpp`] on both evade
//!   (`BossAI::_Reset`, `ScriptedCreature.cpp:549`) and death (`BossAI::_JustDied`, `:558`).
//!   A same-tick `SummonCreature` queued before an evade/death is skipped if the boss is dead or
//!   untracked once the registry is checked after releasing `MapManager`.
//! - One-shot kills on unengaged bosses (both spell kills via `died_guids_like_cpp` and melee
//!   kills via `killed_creature`) engage-and-die in one non-nested pass while the creature stays
//!   on `Map`, without enqueueing engage-only casts/summons for the already-dead boss.
//! - `TriggerGameEvent` (e.g. Patchwerk `10286`) routes to C++ `InstanceScript::TriggerGameEvent`
//!   (`InstanceScript.cpp:130-145`) + `GameEvents::TriggerForPlayer` (`GameEventSender.cpp:54-67`,
//!   `FailCriteria(14)` then `StartCriteria(13)` on `InstanceScriptStateLikeCpp::player_timed_criteria`
//!   using `catalogs.criteria_tree_catalog` wired from `world-server`), not `GameEventMgr::StartEvent`
//!   (`wow-game-events`). `sEventScripts`, `ScriptMgr::OnEventTrigger`, and
//!   `CriteriaType::PlayerTriggerGameEvent` (`73`) remain deferred; timed ticking/expiry
//!   publication (`CriteriaUpdate`/`CriteriaDeleted`) runs inside the post-lifecycle hook.
//! - Newly completed `Done` boss transitions queue `(map_id, instance_id, dungeon_encounter_id)`
//!   for `CriteriaType::DefeatDungeonEncounter` (`165`) and emit `CriteriaUpdate`/`AchievementEarned`
//!   to matching earning online players (UTC offset `0`); `SendBossKillCredit`,
//!   `DefeatDungeonEncounterWhileElegibleForLoot`, LFG updates, and `AtEndOfEncounter` remain deferred.
//! - `EnterPhase` is already applied to the boss state machine's internal phase on emission.
//! - `SpellStart`/`SpellGo` wire broadcast and aura application inside
//!   `execute_smart_pending_casts_like_cpp` remain deferred (`SpellXSpellVisual`, `SpellCooldowns`
//!   GCD flags in `CreatureAggroConfigLikeCpp`, and `RecipientRule::NearbyVisibleDurableSpellCast`
//!   visibility/full-log routing are not carried by `PostLifecycleTalksHookLikeCpp`).

use std::collections::{HashMap, HashSet};
use std::cell::OnceCell;
use std::sync::{Arc, Mutex};

use wow_core::ObjectGuid;
use wow_entities::GoState;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, CriteriaDeleted, CriteriaUpdate, EarnedAchievement,
};
use wow_persistence::InstanceLockPersistencePortLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    SharedCanonicalMapManager, remove_canonical_creature_map_object_on_locked_map_like_cpp,
};
use wow_world_creature::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    AdmittedCreatureExecutionLikeCpp, CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp,
    CreatureTextSpeakerLikeCpp, MapPlayerCombatCallback, NativePlayerDeathFailure,
    PostLifecycleTalksHookLikeCpp, SharedCreatureExecutionLeaseLikeCpp,
    SmartScriptInstanceDataEventLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptTriggeredGameEventLikeCpp, creature_ai_talk_like_cpp,
    execute_smart_pending_casts_like_cpp, summon_temporary_creature_like_cpp,
};
use wow_world_instances::{
    ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterRegistryLikeCpp, BossEncounterActionLikeCpp,
    BossSpellTargetLikeCpp, PendingBossEncounterActionLikeCpp, RaidDifficultyLikeCpp,
    SetBossStateOutcomeLikeCpp, die_active_boss_encounter_like_cpp,
    drain_pending_boss_encounter_actions_like_cpp,
    drain_pending_completed_dungeon_encounters_like_cpp, engage_active_boss_encounter_like_cpp,
    evade_active_boss_encounter_like_cpp, global_active_boss_encounter_registry_like_cpp,
    instance_script_apply_smart_inst_data_with_door_guids_like_cpp,
    instance_script_award_encounter_achievements_on_map_like_cpp,
    instance_script_register_for_map_like_cpp, instance_script_set_guid_data_like_cpp,
    instance_script_tick_all_timed_criteria_like_cpp, instance_script_trigger_game_event_like_cpp,
    persist_instance_script_state_like_cpp, push_pending_boss_encounter_actions_like_cpp,
    push_pending_completed_dungeon_encounter_like_cpp, raid_difficulty_from_map_like_cpp,
    register_active_boss_encounter_summon_like_cpp, tick_active_boss_encounter_like_cpp,
};

#[derive(Debug, Default, PartialEq, Eq)]
struct BossEncounterDispatchSummaryLikeCpp {
    engaged: usize,
    ticked: usize,
    evaded: usize,
    died: usize,
    maps_to_persist: Vec<(u16, u32)>,
}

/// Run the admitted creature combat phases, forward committed engage/tick/evade/death events
/// for WotLK boss creatures to the canonical [`ActiveBossEncounterRegistryLikeCpp`], and persist
/// newly `Done` `InstanceScript` states outside every lock when `persistence` is provided.
#[allow(clippy::too_many_arguments)]
pub async fn run_admitted_creature_combat_phases_with_native_death(
    admission: &AdmittedCreatureExecutionLikeCpp,
    manager: &SharedCanonicalMapManager,
    lease: &SharedCreatureExecutionLeaseLikeCpp,
    inputs: AdmittedCreatureCombatPhaseInputsLikeCpp<'_>,
    combat_call: &mut MapPlayerCombatCallback<'_>,
    submit_respawns: &mut (
             dyn FnMut(&mut Vec<wow_persistence::RespawnPersistenceMutationLikeCpp>) + Send
         ),
    persistence: Option<&dyn InstanceLockPersistencePortLikeCpp>,
) -> Result<AdmittedCreatureCombatPhasesOutcomeLikeCpp, NativePlayerDeathFailure> {
    let outcome = wow_world_creature::run_admitted_creature_combat_phases_with_native_death(
        admission,
        manager,
        lease,
        inputs,
        combat_call,
        submit_respawns,
    )
    .await?;
    if outcome.executed_like_cpp() {
        let summary = drive_admitted_boss_encounters_like_cpp(
            &outcome,
            manager,
            global_active_boss_encounter_registry_like_cpp(),
        );
        if let Some(port) = persistence {
            let _ = persist_newly_done_maps_like_cpp(&summary.maps_to_persist, port).await;
        }
    }
    Ok(outcome)
}

/// Build the post-lifecycle delivery hook attached to [`CreatureTextCatalogsLikeCpp`].
/// Keeps `PlayerRegistry` access strictly inside `wow-world-creature` while draining queued
/// [`BossEncounterActionLikeCpp`] `Talk` and `CastSpell` actions from `wow-world-instances`.
#[must_use]
pub fn boss_encounter_post_lifecycle_hook_like_cpp() -> PostLifecycleTalksHookLikeCpp {
    Arc::new(
        |catalogs, manager, snapshot_recipients, creature_names, admitted_diff_ms, smart_summary| {
            let cached_recipients: OnceCell<Vec<PlayerCreatureTextRecipientLikeCpp>> =
                OnceCell::new();
            let get_recipients = || cached_recipients.get_or_init(snapshot_recipients).clone();
            let mut timed_failed: Vec<(ObjectGuid, u32)> = Vec::new();
            let mut timed_started: Vec<(ObjectGuid, u32)> = Vec::new();
            let mut completed_encounters = drain_pending_completed_dungeon_encounters_like_cpp();

            let pending = drain_pending_boss_encounter_actions_like_cpp();
            let mut deliveries = if pending.is_empty() {
                Vec::new()
            } else {
                let (deliveries, _casts) = collect_boss_encounter_action_deliveries_with_timed_like_cpp(
                    catalogs,
                    manager,
                    global_active_boss_encounter_registry_like_cpp(),
                    &get_recipients,
                    creature_names,
                    pending,
                    &mut timed_failed,
                    &mut timed_started,
                );
                deliveries
            };
            if let Some(summary) = smart_summary {
                drain_smart_triggered_game_events_like_cpp(
                    catalogs,
                    manager,
                    &summary.triggered_game_events,
                    &mut timed_failed,
                    &mut timed_started,
                );
                let (door_updates, smart_completed) =
                    drain_smart_instance_data_events_like_cpp(&summary.instance_data_events);
                completed_encounters.extend(smart_completed);
                if (!door_updates.is_empty() || !summary.pending_casts.is_empty())
                    && let Ok(mut map_guard) = manager.lock()
                {
                    for (map_id, instance_id, go_guid, is_open) in door_updates {
                        if let Some(map_entry) =
                            map_guard.find_map_mut(u32::from(map_id), instance_id)
                        {
                            let state = if is_open {
                                GoState::Active
                            } else {
                                GoState::Ready
                            };
                            let _ = map_entry
                                .map_mut()
                                .set_gameobject_go_state_like_cpp(go_guid, state);
                        }
                    }
                    if !summary.pending_casts.is_empty() {
                        let _ = execute_smart_pending_casts_like_cpp(
                            &mut map_guard,
                            &summary.pending_casts,
                            catalogs.spell_store.as_deref(),
                        );
                    }
                }
            }
            if admitted_diff_ms > 0 {
                timed_failed.extend(instance_script_tick_all_timed_criteria_like_cpp(
                    admitted_diff_ms,
                ));
            }
            if !completed_encounters.is_empty()
                && let Some(catalog) = catalogs.criteria_tree_catalog.as_deref()
            {
                let now_secs = unix_now().max(0) as u64;
                let awarded = award_completed_encounters_like_cpp(
                    manager,
                    &completed_encounters,
                    catalog,
                    now_secs,
                );
                if !awarded.is_empty() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    push_encounter_achievement_deliveries_like_cpp(
                        recipients,
                        &awarded,
                        catalogs.virtual_realm,
                        now_secs,
                        &mut deliveries,
                    );
                }
            }
            if !timed_failed.is_empty() || !timed_started.is_empty() {
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                push_timed_criteria_deliveries_like_cpp(
                    recipients,
                    &timed_failed,
                    &timed_started,
                    &mut deliveries,
                );
            }
            deliveries
        },
    )
}

fn drain_smart_triggered_game_events_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    events: &[SmartScriptTriggeredGameEventLikeCpp],
    timed_failed: &mut Vec<(ObjectGuid, u32)>,
    timed_started: &mut Vec<(ObjectGuid, u32)>,
) {
    if events.is_empty() {
        return;
    }
    let catalog = catalogs.criteria_tree_catalog.as_deref();
    let prepared: Vec<(u16, u32, u32, Option<ObjectGuid>, Vec<ObjectGuid>)> = events
        .iter()
        .filter(|ev| ev.event_id != 0 && ev.instance_id != 0)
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
}

/// Apply `SMART_ACTION_SET_INST_DATA` (`guid.is_none()`) and `SMART_ACTION_SET_INST_DATA64`
/// (`guid.is_some()`, ephemeral `guid_data`) strictly outside `MapManager` lock.
fn drain_smart_instance_data_events_like_cpp(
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

fn enqueue_completed_encounters_like_cpp(
    instance_id: u32,
    transitions: &[(u16, u32, SetBossStateOutcomeLikeCpp)],
) {
    for (t_map_id, _, outcome) in transitions {
        if outcome.transitioned
            && let Some(enc_id) = outcome.dungeon_encounter_completed
        {
            push_pending_completed_dungeon_encounter_like_cpp(*t_map_id, instance_id, enc_id);
        }
    }
}

fn award_completed_encounters_like_cpp(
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

fn push_encounter_achievement_deliveries_like_cpp(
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
fn push_timed_criteria_deliveries_like_cpp(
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

async fn persist_newly_done_maps_like_cpp(
    maps_to_persist: &[(u16, u32)],
    port: &dyn InstanceLockPersistencePortLikeCpp,
) -> usize {
    if maps_to_persist.is_empty() {
        return 0;
    }
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
    let mut persisted = 0usize;
    for &(map_id, instance_id) in maps_to_persist {
        if instance_id == 0 || !seen.insert((map_id, instance_id)) {
            continue;
        }
        if persist_instance_script_state_like_cpp(map_id, instance_id, 0, port)
            .await
            .is_some()
        {
            persisted += 1;
        }
    }
    persisted
}

#[cfg(test)]
fn collect_boss_encounter_action_deliveries_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    snapshot_recipients: &dyn Fn() -> Vec<PlayerCreatureTextRecipientLikeCpp>,
    creature_names: Option<&HashMap<u32, String>>,
    pending: Vec<PendingBossEncounterActionLikeCpp>,
) -> (Vec<CreatureTextDeliveryLikeCpp>, usize) {
    let mut failed = Vec::new();
    let mut started = Vec::new();
    collect_boss_encounter_action_deliveries_with_timed_like_cpp(
        catalogs,
        manager,
        registry,
        snapshot_recipients,
        creature_names,
        pending,
        &mut failed,
        &mut started,
    )
}

#[allow(clippy::too_many_arguments)]
fn collect_boss_encounter_action_deliveries_with_timed_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    snapshot_recipients: &dyn Fn() -> Vec<PlayerCreatureTextRecipientLikeCpp>,
    creature_names: Option<&HashMap<u32, String>>,
    pending: Vec<PendingBossEncounterActionLikeCpp>,
    timed_failed: &mut Vec<(ObjectGuid, u32)>,
    timed_started: &mut Vec<(ObjectGuid, u32)>,
) -> (Vec<CreatureTextDeliveryLikeCpp>, usize) {
    let want_talks = !catalogs.texts.is_empty()
        && pending
            .iter()
            .any(|(_, _, _, a)| matches!(a, BossEncounterActionLikeCpp::Talk { .. }));
    let recipients = if want_talks {
        snapshot_recipients()
    } else {
        Vec::new()
    };

    let mut deliveries = Vec::new();
    let mut pending_casts = Vec::new();
    let mut spawned_summons: Vec<(u16, u32, ObjectGuid, ObjectGuid)> = Vec::new();
    let mut triggered_events: Vec<(u16, u32, u32, Vec<ObjectGuid>)> = Vec::new();
    let mut cast_seq = 0usize;
    let mut casts_executed = 0usize;

    if let Ok(mut map_guard) = manager.lock() {
        for (map_id, instance_id, guid, action) in pending {
            match action {
                BossEncounterActionLikeCpp::Talk { text_id } => {
                    if !want_talks || recipients.is_empty() {
                        continue;
                    }
                    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                    else {
                        continue;
                    };
                    let _ = map_entry
                        .map_mut()
                        .with_creature_mut_like_cpp(guid, |creature| {
                            let entry = creature.entry();
                            let name = creature_names
                                .and_then(|names| names.get(&entry))
                                .cloned()
                                .unwrap_or_else(|| format!("Creature {entry}"));
                            let speaker = CreatureTextSpeakerLikeCpp {
                                guid,
                                entry,
                                name,
                                gender: creature.unit().data().sex,
                                map_id,
                                instance_id,
                                zone_id: 0,
                                area_id: 0,
                                position: creature.position(),
                            };
                            let out = creature_ai_talk_like_cpp(
                                creature,
                                &speaker,
                                text_id,
                                None,
                                catalogs,
                                &recipients,
                            );
                            deliveries.extend(out.deliveries);
                        });
                }
                BossEncounterActionLikeCpp::CastSpell {
                    spell_id, target, ..
                } => {
                    if spell_id == 0 {
                        continue;
                    }
                    let (self_cast, invoker_cast, invoker_guid) = match target {
                        BossSpellTargetLikeCpp::SelfUnit => (true, false, None),
                        BossSpellTargetLikeCpp::CurrentVictim => (false, false, None),
                        BossSpellTargetLikeCpp::OffTankHatefulStrike
                        | BossSpellTargetLikeCpp::RandomPlayer => {
                            let chosen = map_guard
                                .find_map(u32::from(map_id), instance_id)
                                .and_then(|m| m.map().get_typed_creature(guid))
                                .and_then(|c| {
                                    let threat = c.unit().subsystems().combat.sorted_threat_guids();
                                    let attacking = c.unit().attacking();
                                    if matches!(target, BossSpellTargetLikeCpp::OffTankHatefulStrike)
                                    {
                                        threat
                                            .get(1)
                                            .copied()
                                            .or_else(|| threat.first().copied())
                                            .or(attacking)
                                    } else {
                                        let players: Vec<ObjectGuid> = threat
                                            .iter()
                                            .copied()
                                            .filter(ObjectGuid::is_player)
                                            .collect();
                                        let pool = if players.is_empty() {
                                            &threat
                                        } else {
                                            &players
                                        };
                                        pool.get(cast_seq % pool.len().max(1))
                                            .copied()
                                            .or(attacking)
                                    }
                                });
                            cast_seq = cast_seq.wrapping_add(1);
                            (false, true, chosen)
                        }
                    };
                    pending_casts.push(SmartScriptPendingCastLikeCpp {
                        map_id,
                        instance_id,
                        caster_guid: guid,
                        spell_id,
                        cast_flags: 0,
                        self_cast,
                        invoker_cast,
                        invoker_guid,
                    });
                }
                BossEncounterActionLikeCpp::SummonCreature { entry, count } => {
                    if entry == 0 || count == 0 {
                        continue;
                    }
                    let summoner_alive = map_guard
                        .find_map(u32::from(map_id), instance_id)
                        .and_then(|m| m.map().get_typed_creature(guid))
                        .is_some_and(wow_entities::Creature::is_alive);
                    if !summoner_alive {
                        continue;
                    }
                    for _ in 0..count {
                        if let Some(summon_guid) = summon_temporary_creature_like_cpp(
                            &mut map_guard,
                            map_id,
                            instance_id,
                            guid,
                            entry,
                            None,
                            0,
                            true,
                            None,
                            catalogs.summon_templates.as_ref(),
                        ) {
                            spawned_summons.push((map_id, instance_id, guid, summon_guid));
                        }
                    }
                }
                BossEncounterActionLikeCpp::TriggerGameEvent { event_id } => {
                    if event_id == 0 {
                        continue;
                    }
                    let players = map_guard
                        .find_map(u32::from(map_id), instance_id)
                        .map(|m| {
                            m.map()
                                .typed_combat_unit_guids_like_cpp()
                                .into_iter()
                                .filter(ObjectGuid::is_player)
                                .collect()
                        })
                        .unwrap_or_default();
                    triggered_events.push((map_id, instance_id, event_id, players));
                }
                BossEncounterActionLikeCpp::EnterPhase { phase } => {
                    tracing::trace!(
                        map_id,
                        instance_id,
                        %guid,
                        phase,
                        "boss encounter EnterPhase transition applied on state machine"
                    );
                }
                BossEncounterActionLikeCpp::SetInstanceBossState { .. } => {}
            }
        }
        if !pending_casts.is_empty() {
            casts_executed = execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &pending_casts,
                catalogs.spell_store.as_deref(),
            )
            .len();
        }
    }

    // Register tracked summons and dispatch instance game events strictly outside `MapManager` lock.
    for (map_id, instance_id, boss_guid, summon_guid) in spawned_summons {
        let _ = register_active_boss_encounter_summon_like_cpp(
            registry,
            map_id,
            instance_id,
            boss_guid,
            summon_guid,
        );
    }
    let catalog = catalogs.criteria_tree_catalog.as_deref();
    for (map_id, instance_id, event_id, players) in triggered_events {
        let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
        if let Some(outcome) = instance_script_trigger_game_event_like_cpp(
            map_id,
            instance_id,
            event_id,
            None,
            &players,
            catalog,
        ) {
            timed_failed.extend(outcome.failed_criteria);
            timed_started.extend(outcome.started_criteria);
        }
    }

    (deliveries, casts_executed)
}

fn drive_admitted_boss_encounters_like_cpp(
    outcome: &AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
) -> BossEncounterDispatchSummaryLikeCpp {
    let has_melee_kill = outcome
        .player_melee
        .commands
        .iter()
        .any(|cmd| cmd.killed_creature.is_some());
    let has_transitions = !outcome.aggro_committed_starts.is_empty()
        || !outcome.aggro_committed_stops.is_empty()
        || has_melee_kill
        || !outcome.lifecycle.died_guids_like_cpp.is_empty();
    let has_active_for_tick = outcome.admitted_diff_ms > 0
        && !outcome.admitted_creatures.is_empty()
        && registry.lock().ok().is_some_and(|g| !g.is_empty());
    if !has_transitions && !has_active_for_tick {
        return BossEncounterDispatchSummaryLikeCpp::default();
    }

    let engages: Vec<_> = outcome
        .aggro_committed_starts
        .iter()
        .map(|cmd| (cmd.map_id, cmd.instance_id, cmd.attacker_guid))
        .collect();
    let evades: Vec<_> = outcome
        .aggro_committed_stops
        .iter()
        .map(|cmd| (cmd.map_id, cmd.instance_id, cmd.attacker_guid))
        .collect();
    let mut deaths: Vec<_> = outcome.lifecycle.died_guids_like_cpp.clone();
    for cmd in &outcome.player_melee.commands {
        if let Some(kill) = &cmd.killed_creature {
            deaths.push((cmd.map_id, cmd.instance_id, kill.creature_guid));
        }
    }

    drive_boss_encounter_events_like_cpp(
        manager,
        registry,
        &engages,
        &evades,
        &deaths,
        &outcome.admitted_creatures,
        outcome.admitted_diff_ms,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn drive_boss_encounter_events_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    engages: &[ActiveBossEncounterKeyLikeCpp],
    evades: &[ActiveBossEncounterKeyLikeCpp],
    deaths: &[ActiveBossEncounterKeyLikeCpp],
    admitted_creatures: &[ActiveBossEncounterKeyLikeCpp],
    diff_ms: u32,
    enqueue_actions: bool,
) -> BossEncounterDispatchSummaryLikeCpp {
    let mut summary = BossEncounterDispatchSummaryLikeCpp::default();
    let dead_set: HashSet<ActiveBossEncounterKeyLikeCpp> = deaths.iter().copied().collect();
    let evade_set: HashSet<ActiveBossEncounterKeyLikeCpp> = evades
        .iter()
        .copied()
        .filter(|key| !dead_set.contains(key))
        .collect();

    // 1. Snapshot active keys before locking `MapManager` (no nested mutexes).
    let active_before: HashSet<ActiveBossEncounterKeyLikeCpp> =
        if !dead_set.is_empty() || (diff_ms > 0 && !admitted_creatures.is_empty()) {
            registry
                .lock()
                .ok()
                .map(|g| g.active_keys_like_cpp().into_iter().collect())
                .unwrap_or_default()
        } else {
            HashSet::new()
        };

    // 2. Snapshot creature entries/difficulties/HP% under a single short `MapManager` lock.
    let mut engage_snaps: Vec<(u16, u32, ObjectGuid, u32, RaidDifficultyLikeCpp)> = Vec::new();
    let mut one_shot_dead_snaps: HashMap<ActiveBossEncounterKeyLikeCpp, (u32, RaidDifficultyLikeCpp)> =
        HashMap::new();
    let mut tick_snaps: Vec<(u16, u32, ObjectGuid, u8)> = Vec::new();
    if (!engages.is_empty() || !active_before.is_empty() || !dead_set.is_empty())
        && let Ok(map_guard) = manager.lock()
    {
        let mut seen_engages: HashSet<ActiveBossEncounterKeyLikeCpp> = HashSet::new();
        for &(map_id, instance_id, guid) in engages {
            let key = (map_id, instance_id, guid);
            if dead_set.contains(&key) || !seen_engages.insert(key) {
                continue;
            }
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                engage_snaps.push((
                    map_id,
                    instance_id,
                    guid,
                    creature.entry(),
                    raid_difficulty_from_map_like_cpp(entry.difficulty()),
                ));
            }
        }
        for &(map_id, instance_id, guid) in admitted_creatures {
            let key = (map_id, instance_id, guid);
            if !active_before.contains(&key) || dead_set.contains(&key) || evade_set.contains(&key) {
                continue;
            }
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                let data = creature.unit().data();
                let hp_pct = if data.max_health == 0 {
                    0
                } else {
                    ((u128::from(data.health) * 100) / u128::from(data.max_health)).min(100) as u8
                };
                tick_snaps.push((map_id, instance_id, guid, hp_pct));
            }
        }
        for &(map_id, instance_id, guid) in &dead_set {
            let key = (map_id, instance_id, guid);
            if active_before.contains(&key) {
                continue;
            }
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                one_shot_dead_snaps.insert(
                    key,
                    (
                        creature.entry(),
                        raid_difficulty_from_map_like_cpp(entry.difficulty()),
                    ),
                );
            }
        }
    }

    // 3. Apply transitions strictly outside `MapManager` lock.
    for (map_id, instance_id, guid, npc_entry, difficulty) in engage_snaps {
        let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
        if let Some(res) = engage_active_boss_encounter_like_cpp(
            registry, map_id, instance_id, guid, npc_entry, difficulty,
        ) {
            summary.engaged += 1;
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    for (map_id, instance_id, guid, hp_pct) in tick_snaps {
        if let Some(res) = tick_active_boss_encounter_like_cpp(
            registry, map_id, instance_id, guid, diff_ms, hp_pct,
        ) {
            summary.ticked += 1;
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    let mut summons_to_despawn: Vec<(u16, u32, ObjectGuid)> = Vec::new();
    for (map_id, instance_id, guid) in evade_set {
        if let Some(res) =
            evade_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid)
        {
            summary.evaded += 1;
            for summon_guid in res.summons_to_despawn {
                summons_to_despawn.push((map_id, instance_id, summon_guid));
            }
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    for (map_id, instance_id, guid) in dead_set {
        let mut death_res = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid);
        if death_res.is_none()
            && let Some(&(npc_entry, difficulty)) =
                one_shot_dead_snaps.get(&(map_id, instance_id, guid))
        {
            let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
            if engage_active_boss_encounter_like_cpp(
                registry, map_id, instance_id, guid, npc_entry, difficulty,
            )
            .is_some()
            {
                // Intentionally skip enqueueing engage-only casts/summons for an already-dead boss.
                death_res = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid);
            }
        }
        if let Some(res) = death_res {
            summary.died += 1;
            for summon_guid in res.summons_to_despawn {
                summons_to_despawn.push((map_id, instance_id, summon_guid));
            }
            for persist_map_id in res.maps_to_persist {
                summary.maps_to_persist.push((persist_map_id, instance_id));
            }
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    if !summons_to_despawn.is_empty()
        && let Ok(mut map_guard) = manager.lock()
    {
        for (map_id, instance_id, summon_guid) in summons_to_despawn {
            if summon_guid.is_creature() {
                remove_canonical_creature_map_object_on_locked_map_like_cpp(
                    &mut map_guard,
                    u32::from(map_id),
                    instance_id,
                    summon_guid,
                );
            }
        }
    }
    summary
}

#[cfg(test)]
#[path = "../unit_tests/boss_encounter_dispatch.rs"]
mod tests;
