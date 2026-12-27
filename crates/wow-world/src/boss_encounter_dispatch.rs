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
//!   (`wow-game-events`). `ScriptMgr::OnEventTrigger` (via `catalogs.event_trigger_hook`),
//!   `sEventScripts` (immediate `delay == 0` and delayed `delay > 0` scheduled ticks),
//!   `CriteriaType::PlayerTriggerGameEvent` (`73`), Scenario-map
//!   `CriteriaType::AnyoneTriggerGameEventScenario` (`92`), and timed ticking/expiry publication
//!   (`CriteriaUpdate`/`CriteriaDeleted`) all run inside the post-lifecycle hook.
//! - Newly started/ended/completed boss transitions run in C++ `InstanceScript::SetBossState`
//!   order (`InstanceScript.cpp:405-452`): `InProgress` initializes `CombatResurrectionTracker`
//!   and emits `SMSG_INSTANCE_ENCOUNTER_START` (`0x27B6`); `Fail`/`Done` reset combat resurrections
//!   and emit `SMSG_INSTANCE_ENCOUNTER_END` (`0x27BA`) before `Done`'s
//!   `DefeatDungeonEncounterWhileEligibleForLoot` (`97`, fail-closed when unlocked in
//!   `InstanceLockMgr`), `DefeatDungeonEncounter` (`165`), `SMSG_BOSS_KILL` (`0x2951`), LFG
//!   `OnDungeonEncounterDone` (`SMSG_LFG_PLAYER_REWARD` on `CONNECTION_TYPE_REALM` when an active
//!   LFG run exists), and `AtEndOfEncounter` (`SMSG_AURA_UPDATE` / `SMSG_CLEAR_COOLDOWNS`).
//!   (`SMSG_ENCOUNTER_START` `0x2781` and `SMSG_ENCOUNTER_END` `0x2782` are `STATUS_UNHANDLED` in
//!   3.4.3 C++.) `SendAchievementEarned` skips `HIDDEN`, keeps `TRACKING_FLAG` earner-only, and
//!   otherwise emits `CHAT_MSG_GUILD_ACHIEVEMENT` (`0x2F`, realm, excluding earner), then
//!   global `SMSG_BROADCAST_ACHIEVEMENT` (`0x2BBC`, realm) on `REALM_FIRST_{KILL,REACH}` or
//!   nearby same-`PhaseShift` `CHAT_MSG_ACHIEVEMENT` (`0x2E`, realm, including earner), then
//!   `SMSG_ACHIEVEMENT_EARNED` (`0x2643`, instance). Combat-resurrection recharge timers tick when
//!   `admitted_diff_ms > 0` (`SMSG_INSTANCE_ENCOUNTER_GAIN_COMBAT_RESURRECTION_CHARGE` `0x27BC`,
//!   non-nesting locks). Multi-locale `BroadcastTextStore` overlays and
//!   `LFGMgr::MakeNewGroup` DB persistence / dungeon teleport / client-visible cooldown aura
//!   updates remain deferred.
//! - `EnterPhase` is already applied to the boss state machine's internal phase on emission.
//! - Boss `CastSpell` and SmartAI `pending_casts` execute damage, heal, and `APPLY_AURA` (`6`)
//!   effects under `MapManager` and emit `SMSG_SPELL_START` (`0x2C39`), `SMSG_SPELL_GO` (`0x2C3A`,
//!   basic vs `SpellCastLogData` full log per viewer), `SMSG_SPELL_NON_MELEE_DAMAGE_LOG`,
//!   `SMSG_SPELL_HEAL_LOG`, and `SMSG_AURA_UPDATE` (`CONNECTION_TYPE_INSTANCE`) strictly outside
//!   all locks to online in-world same-phase players within 2D `visibility_range`.
//! - Guild-flagged `PlayerTriggerGameEvent` (`73`) and `DefeatDungeonEncounter` (`165`) criteria
//!   skip `Player::achievement_criteria` and evaluate once per distinct guild against
//!   `global_guild_achievement_registry_like_cpp()`, emitting `SMSG_GUILD_CRITERIA_UPDATE`
//!   (`0x29C4`, `realm: true`) to guild-scoped tracking members, `SMSG_BROADCAST_ACHIEVEMENT`
//!   (`0x2BBC`, `guild_achievement: true`) on guild realm-firsts, and
//!   `SMSG_GUILD_ACHIEVEMENT_EARNED` (`0x29C5`, `realm: true`) to online guild members.

mod achievements;
mod bg_runtime;
mod deliveries;
mod driver;
mod event_script_commands;
mod event_scripts;

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use wow_core::ObjectGuid;
use wow_entities::GoState;
use wow_persistence::InstanceLockPersistencePortLikeCpp;
use wow_world_core::session::connection_identity::{unix_now, unix_now_ms_like_cpp};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    CriteriaTypeLikeCpp, SharedCanonicalMapManager, global_guild_achievement_registry_like_cpp,
};
use wow_world_creature::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    AdmittedCreatureExecutionLikeCpp, CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp,
    CreatureTextSpeakerLikeCpp, MapPlayerCombatCallback, NativePlayerDeathFailure,
    PostLifecycleTalksHookLikeCpp, SharedCreatureExecutionLeaseLikeCpp,
    SmartScriptExecutedCastLikeCpp, SmartScriptPendingCastLikeCpp,
    append_executed_smart_cast_deliveries_like_cpp, creature_ai_talk_like_cpp,
    execute_smart_pending_casts_like_cpp, summon_temporary_creature_with_type_like_cpp,
};
use wow_world_instances::{
    ActiveBossEncounterRegistryLikeCpp, BossEncounterActionLikeCpp, BossSpellTargetLikeCpp,
    PendingBossEncounterActionLikeCpp, despawn_active_boss_encounter_summon_like_cpp,
    drain_pending_boss_encounter_actions_like_cpp,
    drain_pending_completed_dungeon_encounters_like_cpp,
    drain_pending_ended_dungeon_encounters_like_cpp,
    drain_pending_started_dungeon_encounters_like_cpp,
    global_active_boss_encounter_registry_like_cpp, instance_script_register_for_map_like_cpp,
    instance_script_tick_all_timed_criteria_like_cpp, instance_script_trigger_game_event_like_cpp,
    register_active_boss_encounter_summon_like_cpp, tick_global_lfg_timeouts_like_cpp,
    tick_lfg_timeouts_on_manager_like_cpp,
};

use self::achievements::{
    push_encounter_achievement_deliveries_like_cpp, push_guild_criteria_event_deliveries_like_cpp,
    push_timed_criteria_deliveries_like_cpp,
};
use self::bg_runtime::process_bg_match_and_outdoor_pvp_ticks_like_cpp;
pub use self::deliveries::{
    BossEncounterLfgContextLikeCpp, BossEncounterLockContextLikeCpp,
    BossEncounterPostLifecycleConfigLikeCpp,
};
use self::deliveries::{
    apply_at_end_of_encounter_like_cpp, award_player_triggered_game_events_like_cpp,
    drain_smart_instance_data_events_like_cpp, drain_smart_pending_player_actions_like_cpp,
    drain_smart_triggered_game_events_like_cpp, process_completed_encounters_like_cpp,
    process_started_encounters_like_cpp, push_instance_encounter_end_deliveries_like_cpp,
    tick_combat_resurrections_like_cpp,
};
use self::driver::{drive_admitted_boss_encounters_like_cpp, persist_newly_done_maps_like_cpp};
pub use self::event_scripts::clear_scheduled_event_scripts_for_tests_like_cpp;
use self::event_scripts::{
    TriggeredGameEventDispatchLikeCpp, dispatch_triggered_game_events_extras_like_cpp,
    tick_scheduled_event_scripts_like_cpp,
};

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
pub fn boss_encounter_post_lifecycle_hook_like_cpp(
    config: BossEncounterPostLifecycleConfigLikeCpp,
) -> PostLifecycleTalksHookLikeCpp {
    Arc::new(
        move |catalogs,
              manager,
              snapshot_recipients,
              lfg_group_for_player,
              creature_names,
              admitted_diff_ms,
              smart_summary,
              dirty_maps| {
            let cached_recipients: OnceCell<Vec<PlayerCreatureTextRecipientLikeCpp>> =
                OnceCell::new();
            let get_recipients = || cached_recipients.get_or_init(snapshot_recipients).clone();
            let mut timed_failed: Vec<(ObjectGuid, u32)> = Vec::new();
            let mut timed_started: Vec<(ObjectGuid, u32)> = Vec::new();
            let mut player_game_events: Vec<(u16, u32, u32, Vec<ObjectGuid>)> = Vec::new();
            let mut event_dispatches: Vec<TriggeredGameEventDispatchLikeCpp> =
                wow_map::take_pending_transport_game_events_like_cpp()
                    .into_iter()
                    .map(|ev| TriggeredGameEventDispatchLikeCpp {
                        map_id: ev.map_id,
                        instance_id: ev.instance_id,
                        event_id: ev.event_id,
                        source_guid: Some(ev.transport_guid),
                        target_guid: Some(ev.transport_guid),
                        players: Vec::new(),
                    })
                    .chain(
                        wow_map::take_pending_game_object_game_events_like_cpp()
                            .into_iter()
                            .map(|ev| TriggeredGameEventDispatchLikeCpp {
                                map_id: ev.map_id,
                                instance_id: ev.instance_id,
                                event_id: ev.event_id,
                                source_guid: ev.source_guid,
                                target_guid: Some(ev.target_guid),
                                players: Vec::new(),
                            }),
                    )
                    .collect();
            for gate in wow_map::take_pending_destructible_gates_destroyed_like_cpp() {
                let _ = wow_world_instances::bg_runtime_destroy_destructible_go_like_cpp(
                    gate.map_id,
                    gate.instance_id,
                    gate.go_entry,
                    gate.attacker_player_guid,
                );
            }
            let mut completed_encounters = drain_pending_completed_dungeon_encounters_like_cpp();
            let mut ended_encounters = drain_pending_ended_dungeon_encounters_like_cpp();
            let mut started_encounters = drain_pending_started_dungeon_encounters_like_cpp();

            let mut executed_casts: Vec<SmartScriptExecutedCastLikeCpp> = Vec::new();
            let pending = drain_pending_boss_encounter_actions_like_cpp();
            let mut deliveries = if pending.is_empty() {
                Vec::new()
            } else {
                let (deliveries, casts) =
                    collect_boss_encounter_action_deliveries_with_timed_like_cpp(
                        catalogs,
                        manager,
                        global_active_boss_encounter_registry_like_cpp(),
                        &get_recipients,
                        creature_names,
                        pending,
                        &mut timed_failed,
                        &mut timed_started,
                        &mut player_game_events,
                        &mut event_dispatches,
                        dirty_maps,
                    );
                executed_casts.extend(casts);
                deliveries
            };
            if let Some(summary) = smart_summary {
                for &(map_id, instance_id, summon_guid, _entry, summoner_guid) in
                    &summary.despawned_temp_summons
                {
                    let _ = despawn_active_boss_encounter_summon_like_cpp(
                        global_active_boss_encounter_registry_like_cpp(),
                        map_id,
                        instance_id,
                        summoner_guid,
                        summon_guid,
                    );
                }
                drain_smart_triggered_game_events_like_cpp(
                    catalogs,
                    manager,
                    &summary.triggered_game_events,
                    &mut timed_failed,
                    &mut timed_started,
                    &mut player_game_events,
                    &mut event_dispatches,
                );
                let (door_updates, smart_completed, smart_ended, smart_started) =
                    drain_smart_instance_data_events_like_cpp(&summary.instance_data_events);
                completed_encounters.extend(smart_completed);
                ended_encounters.extend(smart_ended);
                started_encounters.extend(smart_started);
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
                        executed_casts.extend(execute_smart_pending_casts_like_cpp(
                            &mut map_guard,
                            &summary.pending_casts,
                            catalogs.spell_store.as_deref(),
                            catalogs.spell_duration_store.as_deref(),
                            catalogs.difficulty_store.as_deref(),
                        ));
                    }
                }
                if !summary.pending_player_actions.is_empty() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    drain_smart_pending_player_actions_like_cpp(
                        catalogs,
                        manager,
                        &summary.pending_player_actions,
                        recipients,
                        &mut deliveries,
                    );
                }
            }
            if !event_dispatches.is_empty() {
                let now_secs = unix_now().max(0) as u64;
                let scenario_awarded = dispatch_triggered_game_events_extras_like_cpp(
                    catalogs,
                    manager,
                    &event_dispatches,
                    &|| cached_recipients.get_or_init(snapshot_recipients),
                    &mut executed_casts,
                    dirty_maps,
                    &mut deliveries,
                    now_secs,
                );
                if !scenario_awarded.is_empty() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    push_encounter_achievement_deliveries_like_cpp(
                        manager,
                        catalogs.criteria_tree_catalog.as_deref(),
                        catalogs.broadcast_texts.as_deref(),
                        catalogs.broadcast_text_locales.as_deref(),
                        config.guild_registry.as_deref(),
                        recipients,
                        &scenario_awarded,
                        catalogs.virtual_realm,
                        catalogs.listen_range_say,
                        now_secs,
                        &mut deliveries,
                    );
                }
            }
            if admitted_diff_ms > 0 {
                tick_scheduled_event_scripts_like_cpp(
                    catalogs,
                    manager,
                    admitted_diff_ms,
                    &|| cached_recipients.get_or_init(snapshot_recipients),
                    &mut executed_casts,
                    dirty_maps,
                    &mut deliveries,
                );
            }
            if !executed_casts.is_empty() {
                event_scripts::dispatch_executed_spell_scripts_like_cpp(
                    catalogs,
                    manager,
                    &mut executed_casts,
                    &|| cached_recipients.get_or_init(snapshot_recipients),
                    dirty_maps,
                    &mut deliveries,
                );
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                if !recipients.is_empty() {
                    let map_keys: HashSet<(u16, u32)> = executed_casts
                        .iter()
                        .map(|c| (c.map_id, c.instance_id))
                        .collect();
                    let mut recipient_phases = HashMap::new();
                    if let Ok(map_guard) = manager.lock() {
                        for (map_id, instance_id) in map_keys {
                            let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                            else {
                                continue;
                            };
                            for r in recipients {
                                if r.is_in_world
                                    && r.map_id == map_id
                                    && r.instance_id == instance_id
                                    && let Some(player) = entry.map().get_typed_player(r.guid)
                                {
                                    recipient_phases.insert(
                                        r.guid,
                                        player.unit().world().phase_shift().clone(),
                                    );
                                }
                            }
                        }
                    }
                    append_executed_smart_cast_deliveries_like_cpp(
                        &executed_casts,
                        recipients,
                        &recipient_phases,
                        catalogs.spell_x_spell_visual_store.as_deref(),
                        catalogs.difficulty_store.as_deref(),
                        &mut deliveries,
                    );
                    // C++ `Spell::DoSpellHitOnUnit` (`Spell.cpp:3105`): award `BeSpellTarget` (`28`)
                    // to players hit by SmartAI/boss executed spell casts.
                    if let Some(catalog) = catalogs.criteria_tree_catalog.as_deref()
                        && catalog.criteria_count() > 0
                    {
                        let now_secs = unix_now().max(0) as u64;
                        let mut spell_target_awarded = Vec::new();
                        if let Ok(mut map_guard) = manager.lock() {
                            for cast in &executed_casts {
                                if cast.spell_id == 0 || !cast.target_guid.is_player() {
                                    continue;
                                }
                                if let Some(entry) =
                                    map_guard.find_map_mut(u32::from(cast.map_id), cast.instance_id)
                                {
                                    spell_target_awarded.extend(
                                        wow_world_instances::instance_script_award_criteria_on_map_like_cpp(
                                            entry.map_mut(),
                                            &[cast.target_guid],
                                            catalog,
                                            CriteriaTypeLikeCpp::BeSpellTarget,
                                            cast.spell_id,
                                            now_secs,
                                        ),
                                    );
                                }
                            }
                        }
                        if !spell_target_awarded.is_empty() {
                            push_encounter_achievement_deliveries_like_cpp(
                                manager,
                                Some(catalog),
                                catalogs.broadcast_texts.as_deref(),
                                catalogs.broadcast_text_locales.as_deref(),
                                config.guild_registry.as_deref(),
                                recipients,
                                &spell_target_awarded,
                                catalogs.virtual_realm,
                                catalogs.listen_range_say,
                                now_secs,
                                &mut deliveries,
                            );
                        }
                    }
                }
            }
            if admitted_diff_ms > 0 {
                timed_failed.extend(instance_script_tick_all_timed_criteria_like_cpp(
                    admitted_diff_ms,
                ));
                tick_combat_resurrections_like_cpp(
                    manager,
                    admitted_diff_ms,
                    || cached_recipients.get_or_init(snapshot_recipients),
                    &mut deliveries,
                );
                let lfg_dungeons = config.lfg.as_ref().map(|c| c.lfg_dungeon_store.as_ref());
                let lfg_timeouts = if let Some(override_mgr) = config
                    .lfg
                    .as_ref()
                    .and_then(|c| c.lfg_manager_override.as_ref())
                {
                    let mut mgr = override_mgr.lock().unwrap_or_else(|p| p.into_inner());
                    tick_lfg_timeouts_on_manager_like_cpp(&mut mgr, unix_now(), lfg_dungeons)
                } else {
                    tick_global_lfg_timeouts_like_cpp(unix_now(), lfg_dungeons)
                };
                if !lfg_timeouts.is_empty() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    for item in lfg_timeouts {
                        if let Some(r) = recipients.iter().find(|r| r.guid == item.recipient_guid) {
                            deliveries.push(CreatureTextDeliveryLikeCpp {
                                recipient_guid: r.guid,
                                registration: r.registration,
                                packet_bytes: item.packet_bytes,
                                realm: true,
                            });
                        }
                    }
                }
                let bg_ticks =
                    wow_world_instances::tick_global_bg_matchmaker_like_cpp(unix_now_ms_like_cpp());
                if !bg_ticks.is_empty() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    for item in bg_ticks {
                        if let Some(r) = recipients.iter().find(|r| r.guid == item.recipient_guid) {
                            deliveries.push(CreatureTextDeliveryLikeCpp {
                                recipient_guid: r.guid,
                                registration: r.registration,
                                packet_bytes: item.packet_bytes,
                                realm: true,
                            });
                        }
                    }
                }
                process_bg_match_and_outdoor_pvp_ticks_like_cpp(
                    admitted_diff_ms,
                    catalogs,
                    &config,
                    manager,
                    || cached_recipients.get_or_init(snapshot_recipients),
                    dirty_maps,
                    &mut deliveries,
                );
            }
            // C++ wire order (`GameEventSender.cpp:54-67`, `InstanceScript.cpp:435-444`):
            // 1. Timed FailCriteria / StartCriteria
            // 2. PlayerTriggerGameEvent (73)
            // 3. DefeatDungeonEncounterWhileEligibleForLoot (97) -> DefeatDungeonEncounter (165)
            // 4. SMSG_BOSS_KILL (0x2951), even when criteria_tree_catalog is None or awarded is empty
            // 5. LFG OnDungeonEncounterDone (`SMSG_LFG_PLAYER_REWARD` queued with `realm: true`)
            if !timed_failed.is_empty() || !timed_started.is_empty() {
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                push_timed_criteria_deliveries_like_cpp(
                    catalogs.criteria_tree_catalog.as_deref(),
                    recipients,
                    &timed_failed,
                    &timed_started,
                    &mut deliveries,
                );
            }
            if !player_game_events.is_empty()
                && let Some(catalog) = catalogs.criteria_tree_catalog.as_deref()
            {
                let now_secs = unix_now().max(0) as u64;
                let awarded = award_player_triggered_game_events_like_cpp(
                    manager,
                    &player_game_events,
                    catalog,
                    now_secs,
                );
                if !awarded.is_empty() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    push_encounter_achievement_deliveries_like_cpp(
                        manager,
                        Some(catalog),
                        catalogs.broadcast_texts.as_deref(),
                        catalogs.broadcast_text_locales.as_deref(),
                        config.guild_registry.as_deref(),
                        recipients,
                        &awarded,
                        catalogs.virtual_realm,
                        catalogs.listen_range_say,
                        now_secs,
                        &mut deliveries,
                    );
                }
                if config.guild_registry.is_some() {
                    let recipients = cached_recipients.get_or_init(snapshot_recipients);
                    for (_, _, event_id, players) in &player_game_events {
                        if *event_id != 0 && !players.is_empty() {
                            push_guild_criteria_event_deliveries_like_cpp(
                                catalog,
                                config.guild_registry.as_deref(),
                                global_guild_achievement_registry_like_cpp(),
                                recipients,
                                players,
                                CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
                                *event_id,
                                now_secs,
                                &mut deliveries,
                            );
                        }
                    }
                }
            }
            if !started_encounters.is_empty() {
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                process_started_encounters_like_cpp(
                    catalogs,
                    manager,
                    &started_encounters,
                    &ended_encounters,
                    recipients,
                    &mut deliveries,
                );
            }
            if !ended_encounters.is_empty() {
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                push_instance_encounter_end_deliveries_like_cpp(
                    &ended_encounters,
                    recipients,
                    &mut deliveries,
                );
            }
            if !completed_encounters.is_empty() {
                let now_secs = unix_now().max(0) as u64;
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                process_completed_encounters_like_cpp(
                    manager,
                    &completed_encounters,
                    catalogs.criteria_tree_catalog.as_deref(),
                    catalogs.broadcast_texts.as_deref(),
                    catalogs.broadcast_text_locales.as_deref(),
                    &config,
                    lfg_group_for_player,
                    recipients,
                    catalogs.virtual_realm,
                    catalogs.listen_range_say,
                    now_secs,
                    &mut deliveries,
                );
            }
            if !ended_encounters.is_empty() {
                let recipients = cached_recipients.get_or_init(snapshot_recipients);
                apply_at_end_of_encounter_like_cpp(
                    manager,
                    &ended_encounters,
                    catalogs.spell_store.as_deref(),
                    config
                        .encounter_lock
                        .as_ref()
                        .map(|lock| lock.difficulty_store.as_ref()),
                    recipients,
                    &mut deliveries,
                );
            }
            deliveries
        },
    )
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
    let mut player_events = Vec::new();
    let mut event_dispatches = Vec::new();
    let mut dirty_maps = Vec::new();
    let (deliveries, casts) = collect_boss_encounter_action_deliveries_with_timed_like_cpp(
        catalogs,
        manager,
        registry,
        snapshot_recipients,
        creature_names,
        pending,
        &mut failed,
        &mut started,
        &mut player_events,
        &mut event_dispatches,
        &mut dirty_maps,
    );
    (deliveries, casts.len())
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
    player_game_events: &mut Vec<(u16, u32, u32, Vec<ObjectGuid>)>,
    event_dispatches: &mut Vec<TriggeredGameEventDispatchLikeCpp>,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> (
    Vec<CreatureTextDeliveryLikeCpp>,
    Vec<SmartScriptExecutedCastLikeCpp>,
) {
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
    let mut triggered_events: Vec<(u16, u32, ObjectGuid, u32, Vec<ObjectGuid>)> = Vec::new();
    let mut cast_seq = 0usize;
    let mut executed_casts = Vec::new();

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
                                    if matches!(
                                        target,
                                        BossSpellTargetLikeCpp::OffTankHatefulStrike
                                    ) {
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
                        if let Some(summon_guid) = summon_temporary_creature_with_type_like_cpp(
                            &mut map_guard,
                            map_id,
                            instance_id,
                            guid,
                            entry,
                            None,
                            wow_constants::object::TempSummonType::ManualDespawn,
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
                    triggered_events.push((map_id, instance_id, guid, event_id, players));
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
            executed_casts = execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &pending_casts,
                catalogs.spell_store.as_deref(),
                catalogs.spell_duration_store.as_deref(),
                catalogs.difficulty_store.as_deref(),
            );
        }
    }

    // Register tracked summons and dispatch instance game events strictly outside `MapManager` lock.
    for (map_id, instance_id, boss_guid, summon_guid) in spawned_summons {
        if !dirty_maps.contains(&(map_id, instance_id)) {
            dirty_maps.push((map_id, instance_id));
        }
        let _ = register_active_boss_encounter_summon_like_cpp(
            registry,
            map_id,
            instance_id,
            boss_guid,
            summon_guid,
        );
    }
    let catalog = catalogs.criteria_tree_catalog.as_deref();
    for (map_id, instance_id, boss_guid, event_id, players) in triggered_events {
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
        event_dispatches.push(TriggeredGameEventDispatchLikeCpp {
            map_id,
            instance_id,
            event_id,
            source_guid: Some(boss_guid),
            target_guid: None,
            players: players.clone(),
        });
        if !players.is_empty() {
            player_game_events.push((map_id, instance_id, event_id, players));
        }
    }

    (deliveries, executed_casts)
}

#[cfg(test)]
#[path = "../unit_tests/boss_encounter_dispatch.rs"]
mod tests;
