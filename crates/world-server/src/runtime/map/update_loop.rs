//! Canonical World/Map phase producer and its shutdown boundary.
use std::collections::BTreeSet;
use std::sync::{Arc, atomic::Ordering};
use std::time::{Duration, Instant};

use tracing::{debug, info};
use wow_persistence::GameEventPersistencePortLikeCpp;

use crate::deliver_canonical_map_object_values_updates_like_cpp;

use super::super::canonical_creature_runtime::{
    CanonicalCreatureRuntimeLikeCpp, deliver_canonical_creature_phases_like_cpp,
};
use super::super::map_tick::{
    continue_map_recovery_prelude, player_recovery_pass_maps, prepare_map_recovery_prelude,
};
use super::super::{deferred_visibility, map_session_pass, world_session_pass};
#[allow(unused_imports)]
use super::{
    CanonicalGameEventSchedulerLikeCpp, CanonicalRespawnConditionSchedulerLikeCpp,
    LoadedGridCreatureRespawnCachesLikeCpp, PlayerRegistry, RespawnDbMutationAckLikeCpp,
    RespawnDbWriterSenderLikeCpp, SharedCanonicalMapManager, SharedCanonicalSpawnMetadataLikeCpp,
    SharedRespawnDbMutationOrderLikeCpp, SharedRespawnDbProducerStopLikeCpp,
    SharedWorldStateMgrLikeCpp, canonical_map_coordinator_id_like_cpp,
    canonical_map_tick_begin_like_cpp, consume_game_event_live_update_side_effects_like_cpp,
    current_unix_time_secs_like_cpp, execute_game_event_seasonal_quest_db_deletes_like_cpp,
    execute_game_event_world_event_state_db_bridge_like_cpp,
    fanout_reset_event_seasonal_quests_to_player_sessions_after_db_delete_like_cpp,
    load_loaded_grid_area_triggers_like_cpp,
    materialize_game_event_world_event_state_db_bridge_like_cpp,
    represented_game_event_world_conditions_met_like_cpp, warn_about_sync_queries_scope_like_cpp,
};
use super::{
    drain_manual_game_event_outcomes_like_cpp, has_pending_manual_game_event_outcomes_like_cpp,
};
use wow_world_core::game_event_db_writer::{
    drain_game_event_db_writer_like_cpp, spawn_game_event_db_writer_like_cpp,
};

pub(crate) struct CanonicalMapLifecycleOwnersLikeCpp {
    pub instance_lock_mgr: Arc<std::sync::RwLock<wow_instances::InstanceLockMgr>>,
    pub group_registry: Arc<wow_social::group::GroupRegistry>,
    realm_id: u16,
}

impl CanonicalMapLifecycleOwnersLikeCpp {
    pub(crate) fn new(
        instance_lock_mgr: Arc<std::sync::RwLock<wow_instances::InstanceLockMgr>>,
        group_registry: Arc<wow_social::group::GroupRegistry>,
        realm_id: u16,
    ) -> Self {
        Self {
            instance_lock_mgr,
            group_registry,
            realm_id,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DestroyedMapCleanupSummaryLikeCpp {
    pub locks_cleared: u32,
    pub lock_cleanup_failures: u32,
    pub group_links_removed: u32,
}

pub(crate) fn consume_destroyed_map_cleanup_like_cpp(
    destroyed_maps: &[wow_map::MapTickDestroyedMapLikeCpp],
    owners: &CanonicalMapLifecycleOwnersLikeCpp,
) -> DestroyedMapCleanupSummaryLikeCpp {
    let mut summary = DestroyedMapCleanupSummaryLikeCpp::default();
    for destroyed in destroyed_maps {
        if let Some(context) = destroyed.instance_lock_context {
            let cleared = i64::try_from(context.owner_guid_counter)
                .ok()
                .and_then(|counter| {
                    owners.instance_lock_mgr.write().ok().map(|mut manager| {
                        manager.set_instance_lock_in_use_like_cpp(
                            wow_core::ObjectGuid::create_player(owners.realm_id, counter),
                            destroyed.key.map_id,
                            context.difficulty_id,
                            context.instance_id,
                            false,
                        )
                    })
                })
                .unwrap_or(false);
            if cleared {
                summary.locks_cleared += 1;
            } else {
                summary.lock_cleanup_failures += 1;
                tracing::error!(
                    map_id = destroyed.key.map_id,
                    instance_id = context.instance_id,
                    difficulty_id = context.difficulty_id,
                    owner_guid_counter = context.owner_guid_counter,
                    "failed to clear destroyed map's exact instance lock in-use state"
                );
            }
        }

        if let Some(group_guid) = destroyed.owning_group_guid
            && let Ok(outcome) = owners
                .group_registry
                .unlink_owned_instance_transition_like_cpp(
                    group_guid,
                    destroyed.key.map_id,
                    destroyed.key.instance_id,
                )
            && outcome.facts
        {
            summary.group_links_removed += 1;
        }
    }
    summary
}

fn consume_pending_instance_map_last_leave_checks_like_cpp(
    map_manager: &SharedCanonicalMapManager,
    owners: &CanonicalMapLifecycleOwnersLikeCpp,
) {
    let snapshots = match map_manager.lock() {
        Ok(mut manager) => manager.take_pending_instance_map_last_leave_checks_like_cpp(),
        Err(_) => {
            tracing::error!("Canonical MapManager mutex poisoned before last-leave expiry check");
            return;
        }
    };

    for snapshot in snapshots {
        let context = snapshot.instance_lock_context;
        let Ok(owner_counter) = i64::try_from(context.owner_guid_counter) else {
            continue;
        };
        let owner_guid = wow_core::ObjectGuid::create_player(owners.realm_id, owner_counter);
        let lock_is_expired = {
            let Ok(lock_manager) = owners.instance_lock_mgr.read() else {
                continue;
            };
            lock_manager
                .find_instance_lock_exact_like_cpp(
                    owner_guid,
                    snapshot.key.map_id,
                    context.difficulty_id,
                    snapshot.key.instance_id,
                )
                .is_some_and(|lock| lock.is_expired_at(snapshot.leave_time))
        };
        if !lock_is_expired {
            continue;
        }

        match map_manager.lock() {
            Ok(mut manager) => {
                manager.arm_expired_instance_unload_like_cpp(snapshot);
            }
            Err(_) => {
                tracing::error!(
                    "Canonical MapManager mutex poisoned while applying last-leave expiry"
                );
            }
        }
    }
}

fn deliver_instance_map_expiry_updates_like_cpp(
    updates: &[wow_map::manager::MapTickInstanceExpiryUpdateLikeCpp],
    player_registry: &PlayerRegistry,
) {
    let Some(map_manager) = player_registry.canonical_map_manager_like_cpp() else {
        return;
    };
    for update in updates {
        if !matches!(
            &update.update.reset_result,
            wow_map::InstanceResetResultLikeCpp::NotEmpty { .. }
        ) {
            continue;
        }
        let map_is_current = map_manager.lock().ok().is_some_and(|manager| {
            manager.map_incarnation_like_cpp(update.key) == Some(update.incarnation)
                && manager
                    .find_map(update.key.map_id, update.key.instance_id)
                    .is_some_and(|map| {
                        map.instance_lock_context() == Some(update.update.instance_lock_context)
                    })
        });
        if !map_is_current {
            continue;
        }
        for occupant in &update.occupants {
            let Some((registration, _)) = player_registry.selected_packet_recipient_at_residence(
                occupant.guid,
                occupant.handle,
                update.key,
                occupant.residence_revision,
                None,
            ) else {
                continue;
            };
            let command = wow_world::session::mailbox::ExpireInstanceMapOccupantLikeCppCommand {
                recipient: occupant.guid,
                handle: occupant.handle,
                residence_revision: occupant.residence_revision,
                map_key: update.key,
                map_incarnation: update.incarnation,
                event_time: update.update.event_time,
                instance_lock_context: update.update.instance_lock_context,
                has_instance_script: update.update.has_instance_script,
            };
            let _ = player_registry.queue_current_command_reliably(
                registration,
                wow_world::session::mailbox::SessionCommand::ExpireInstanceMapOccupantLikeCpp(
                    command,
                ),
            );
        }
    }
}

pub(crate) fn spawn_canonical_map_update_loop(
    map_manager: SharedCanonicalMapManager,
    tick_interval_ms: u32,
    respawn_condition_interval_ms: u32,
    canonical_spawn_metadata: SharedCanonicalSpawnMetadataLikeCpp,
    condition_store: Arc<wow_data::ConditionEntriesByTypeStore>,
    map_store: Arc<wow_data::MapStore>,
    game_event_persistence: Arc<dyn GameEventPersistencePortLikeCpp>,
    respawn_db_writer_tx: RespawnDbWriterSenderLikeCpp,
    respawn_db_mutation_order: SharedRespawnDbMutationOrderLikeCpp,
    respawn_db_producer_stop: SharedRespawnDbProducerStopLikeCpp,
    loaded_grid_creature_respawn_caches: LoadedGridCreatureRespawnCachesLikeCpp,
    area_trigger_template_store: Arc<wow_data::AreaTriggerTemplateStore>,
    mut game_event_scheduler: CanonicalGameEventSchedulerLikeCpp,
    player_registry: Arc<PlayerRegistry>,
    lifecycle_owners: CanonicalMapLifecycleOwnersLikeCpp,
    active_session_registry: Arc<crate::ActiveWorldSessionRegistryLikeCpp>,
    battlemaster_list_store: Arc<wow_data::BattlemasterListStore>,
    world_state_mgr: SharedWorldStateMgrLikeCpp,
    // #1263 F6-8D3b-1: the canonical creature runtime; production always
    // passes it, map-only tests may omit it.
    mut canonical_creature_runtime: Option<CanonicalCreatureRuntimeLikeCpp>,
    // #1444: the `world.*` linked-module hooks; `world.update` runs once per
    // completed tick, after every guard of the tick was released.
    mut world_module_hooks: crate::module_hooks::WorldModuleHooksLikeCpp,
) -> tokio::task::JoinHandle<()> {
    if world_module_hooks.creature_events_wanted_like_cpp()
        && let Ok(mut manager) = map_manager.lock()
    {
        manager.set_record_creature_lifecycle_events_like_cpp(true);
    }
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(Duration::from_millis(u64::from(tick_interval_ms)));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        let mut last_tick = Instant::now();
        let mut next_queue_sample =
            std::env::var_os("RUSTYCORE_PACKET_DUMP_DIR").map(|_| last_tick);
        // Identifies one split tick, so a completion that arrives after its
        // tick resumed cannot be counted as this tick's (#787). The coordinator
        // id distinguishes this loop from any other that could admit a pass, so
        // a matching epoch from a different coordinator is still refused.
        let mut tick_epoch: u64 = 0;
        let coordinator_id = canonical_map_coordinator_id_like_cpp();
        let mut unresolved_phase_permits: Vec<(
            std::sync::Arc<wow_world::session::mailbox::SessionPhasePermitLikeCpp>,
            Instant,
        )> = Vec::new();
        // Retain the obligation, not a mutable copy of its phase. Only the
        // canonical Player operation can release this fail-stop boundary.
        let mut unresolved_native_death: Option<wow_map::PlayerHandle> = None;
        // Retirement completion is an event emitted only after the DB writer
        // commits. Failed SQL stays in its retry queue; there is no per-id
        // acknowledgement object to poll while the allocator fence remains.
        let (retirement_completion_tx, mut retirement_completion_rx) =
            tokio::sync::mpsc::unbounded_channel();
        let mut respawn_condition_scheduler =
            CanonicalRespawnConditionSchedulerLikeCpp::new(respawn_condition_interval_ms);
        let (game_event_db_writer_tx, game_event_db_writer_handle) =
            spawn_game_event_db_writer_like_cpp(game_event_persistence);
        loop {
            interval.tick().await;
            if next_queue_sample.is_some_and(|due| Instant::now() >= due) {
                let totals = player_registry.command_queue_totals();
                info!(
                    command_full = totals.command_full,
                    command_disconnected = totals.command_disconnected,
                    command_stale = totals.command_stale,
                    retry_full = totals.retry_full,
                    "Instance soak command queue totals"
                );
                next_queue_sample = Some(Instant::now() + Duration::from_secs(30));
            }
            let stop_after_tick = respawn_db_producer_stop.load(Ordering::Acquire);

            // Shutdown has handed session control to their task owners. Do not
            // admit simulation over that finalization. The existing final
            // respawn tick is requested only after the session drain.
            if active_session_registry.is_shutting_down_like_cpp() {
                if !stop_after_tick {
                    continue;
                }
                if active_session_registry.len_like_cpp() != 0 {
                    // Shutdown already reports the failed session drain. A
                    // retained finalizer cannot authorize a final simulation tick.
                    break;
                }
            }

            // C++ `World::Update` refreshes the game clock once, in
            // `_UpdateGameTime` before `UpdateSessions` (`World.cpp:2566-2570`),
            // and `Map::Update`/`ProcessRespawns`/`Creature::Update` read that
            // same `GameTime` after the sessions ran. `now` is therefore taken
            // here, before the session passes, and is not re-captured.
            let now = Instant::now();
            let unix_time_ns = wow_core::GameTime::unix_time_nanos();
            let mut diff_ms = now
                .duration_since(last_tick)
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            last_tick = now;

            if diff_ms == 0 {
                if !stop_after_tick {
                    continue;
                }
                diff_ms = 1;
            }

            world_session_pass::retain_unresolved_phase_permits_like_cpp(
                &mut unresolved_phase_permits,
                now,
            );
            if !unresolved_phase_permits.is_empty() {
                tracing::error!(
                    tick_epoch,
                    unresolved = unresolved_phase_permits.len(),
                    "Canonical producer barrier held: admitted passes have not accounted for their effects"
                );
                if stop_after_tick {
                    break;
                }
                continue;
            }
            if let Some(handle) = unresolved_native_death {
                let still_owned = map_manager
                    .lock()
                    .ok()
                    .and_then(|manager| {
                        manager.with_player_like_cpp(handle, |player| {
                            player.native_death_operation_snapshot().is_some()
                        })
                    })
                    .unwrap_or(true);
                if still_owned {
                    tracing::error!(
                        ?handle,
                        "Canonical producer held by unresolved native Player death"
                    );
                    if stop_after_tick {
                        break;
                    }
                    continue;
                }
                unresolved_native_death = None;
            }

            let mut completed_retirements = Vec::new();
            while let Ok(retired) = retirement_completion_rx.try_recv() {
                completed_retirements.push(retired);
            }
            if !completed_retirements.is_empty() {
                let Ok(mut manager) = map_manager.lock() else {
                    tracing::error!(
                        "Canonical MapManager mutex poisoned while releasing retired instance ids"
                    );
                    break;
                };
                for retired in completed_retirements {
                    if !manager.complete_instance_id_retirement_like_cpp(retired) {
                        tracing::error!(
                            ?retired,
                            "retired instance id acknowledgement had no pending owner"
                        );
                    }
                }
            }

            tick_epoch = tick_epoch.wrapping_add(1);
            let phase_ack_timeout = Duration::from_millis(u64::from(tick_interval_ms.max(1)));

            // C++ `World::Update` runs `UpdateSessions(diff)` (`World.cpp:2704`)
            // over every session — character screen included — and only then
            // `MapManager::Update(diff)` (`World.cpp:2748`). The world pass
            // therefore completes before this step admits a map tick, and no
            // session drives itself in between.
            let world_pass_summary = world_session_pass::run_world_phase_session_passes_like_cpp(
                &active_session_registry.world_phase_participants_like_cpp(),
                coordinator_id,
                tick_epoch,
                diff_ms,
                phase_ack_timeout,
            )
            .await;
            if !world_pass_summary.quiescent_like_cpp() {
                tracing::error!(
                    tick_epoch,
                    unresolved_after_start = world_pass_summary.unresolved_after_start,
                    "Skipping the canonical map tick: a world-phase pass left live effects"
                );
                record_unresolved_permits(
                    &mut unresolved_phase_permits,
                    world_pass_summary.unresolved_permits,
                );
                if stop_after_tick {
                    break;
                }
                continue;
            }
            if world_pass_summary.stalled_ms > 0 || world_pass_summary.send_failed > 0 {
                debug!(
                    tick_epoch,
                    participants = world_pass_summary.participants,
                    completed = world_pass_summary.completed,
                    revoked_before_start = world_pass_summary.revoked_before_start,
                    send_failed = world_pass_summary.send_failed,
                    stalled_ms = world_pass_summary.stalled_ms,
                    "The world phase of this step did not run for every session"
                );
            }
            if active_session_registry.is_shutting_down_like_cpp() && !stop_after_tick {
                continue;
            }

            // `InstanceMap::RemovePlayerFromMap` checks the live attached lock
            // only after the last reference leaves. Resolve its owned intent
            // outside MapManager, before the next admission/unload check.
            consume_pending_instance_map_last_leave_checks_like_cpp(
                &map_manager,
                &lifecycle_owners,
            );

            let (area_trigger_sweep_summary, session_plan) = {
                // Respawn mutations of every producer share this ordering
                // gate. Statements are coalesced before releasing it, so
                // mailbox replacement order is the same as mutation order even
                // when this loop later awaits unrelated game-event DB work.
                let _respawn_db_mutation_order = respawn_db_mutation_order
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let Ok(mut manager) = map_manager.lock() else {
                    tracing::error!(
                        "Canonical MapManager mutex poisoned; stopping map update loop"
                    );
                    break;
                };
                let Ok(canonical_spawn_metadata) = canonical_spawn_metadata.lock() else {
                    tracing::error!(
                        "CanonicalSpawnMetadataLikeCpp mutex poisoned; stopping map update loop"
                    );
                    break;
                };
                let area_trigger_sweep_summary = load_loaded_grid_area_triggers_like_cpp(
                    &mut manager,
                    &canonical_spawn_metadata,
                    area_trigger_template_store.as_ref(),
                    &loaded_grid_creature_respawn_caches,
                );
                let session_plan = canonical_map_tick_begin_like_cpp(&mut manager, diff_ms);
                drop(canonical_spawn_metadata);
                drop(manager);
                (area_trigger_sweep_summary, session_plan)
            };

            if let Some(plan) = session_plan.as_ref() {
                for &retired in &plan.instance_ids_to_retire {
                    let mutation =
                        wow_persistence::RespawnPersistenceMutationLikeCpp::RetireInstanceChestMoney {
                            realm_id: lifecycle_owners.realm_id,
                            map_id: retired.key.map_id,
                            instance_id: retired.key.instance_id,
                        };
                    if respawn_db_writer_tx
                        .submit(
                            mutation,
                            Some(RespawnDbMutationAckLikeCpp::RetireInstanceChestMoney {
                                retired,
                                completion_tx: retirement_completion_tx.clone(),
                            }),
                        )
                        .is_err()
                    {
                        tracing::error!(
                            ?retired,
                            "shared database writer stopped before instance chest retirement"
                        );
                        if let Ok(mut manager) = map_manager.lock() {
                            manager.retry_instance_id_retirement_submission_like_cpp(retired);
                        } else {
                            tracing::error!(
                                ?retired,
                                "MapManager mutex poisoned while requeuing chest retirement"
                            );
                        }
                    }
                }
                let _ = consume_destroyed_map_cleanup_like_cpp(
                    plan.plan.destroyed_maps_like_cpp(),
                    &lifecycle_owners,
                );
            }

            // #787: every synchronous guard of the split is released above,
            // including the respawn mutation-order gate, before any session
            // request is delivered or any completion awaited. C++ drives these
            // sessions inside `Map::Update` (`Maps/Map.cpp:669-680`); RustyCore
            // asks each admitted session to run that pass in its own task and
            // waits for its completion boundary here.
            let session_pass_summary = if let Some(plan) = session_plan.as_ref() {
                map_session_pass::run_map_phase_session_passes_like_cpp(
                    &plan.participants,
                    player_registry.as_ref(),
                    coordinator_id,
                    tick_epoch,
                    plan.plan.effective_diff_ms(),
                    phase_ack_timeout,
                )
                .await
            } else {
                map_session_pass::MapSessionPassSummaryLikeCpp::default()
            };
            if session_pass_summary.stalled_ms > 0 || session_pass_summary.send_failed > 0 {
                debug!(
                    tick_epoch,
                    participants = session_pass_summary.participants,
                    completed = session_pass_summary.completed,
                    revoked_before_start = session_pass_summary.revoked_before_start,
                    refused_before_start = session_pass_summary.refused_before_start,
                    send_failed = session_pass_summary.send_failed,
                    unaddressable = session_pass_summary.unaddressable,
                    stalled_ms = session_pass_summary.stalled_ms,
                    "Canonical map tick waited past its deadline for an admitted session pass"
                );
            }

            let Some(session_plan) = session_plan else {
                if stop_after_tick {
                    break;
                }
                continue;
            };
            if !session_pass_summary.quiescent_like_cpp() {
                record_unresolved_permits(
                    &mut unresolved_phase_permits,
                    session_pass_summary.unresolved_permits,
                );
                tracing::error!(
                    tick_epoch,
                    unresolved_after_start = session_pass_summary.unresolved_after_start,
                    "Abandoning the canonical map tick: an admitted session pass left live effects"
                );
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(session_plan.plan);
                }
                if stop_after_tick {
                    break;
                }
                continue;
            }
            if session_pass_summary.blocks_tick_tail {
                tracing::error!(
                    tick_epoch,
                    completed = session_pass_summary.completed,
                    "Abandoning the canonical map tick after an untrusted terminal session-pass reply"
                );
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(session_plan.plan);
                }
                if stop_after_tick {
                    break;
                }
                continue;
            }
            // Movement/spell packets can also admit native death inside the
            // Map session pass. A stopped body must fence this same tick before
            // respawns, Player timers or another combat producer can mutate it.
            let pending_native = {
                let Ok(manager) = map_manager.lock() else {
                    tracing::error!("Canonical MapManager mutex poisoned after Session passes");
                    break;
                };
                session_plan
                    .participants
                    .iter()
                    .flat_map(|map| &map.participants)
                    .find_map(|participant| {
                        manager
                            .with_player_like_cpp(participant.handle, |player| {
                                player.has_unresolved_native_death_operation()
                            })
                            .unwrap_or(false)
                            .then_some(participant.handle)
                    })
            };
            if let Some(handle) = pending_native {
                unresolved_native_death = Some(handle);
                tracing::error!(
                    ?handle,
                    "Abandoning Map tick: Session retains unresolved native death"
                );
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(session_plan.plan);
                }
                continue;
            }
            if active_session_registry.is_shutting_down_like_cpp() && !stop_after_tick {
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(session_plan.plan);
                }
                continue;
            }

            // Run respawns and freeze the Players reached by this tick's real
            // object-update visit before asking Sessions to advance timers.
            // DB intents are submitted under the existing mutation-order gate
            // before any Recovery request can suspend this producer.
            let prepared = {
                let _respawn_db_mutation_order = respawn_db_mutation_order
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let prepared = {
                    let Ok(mut manager) = map_manager.lock() else {
                        tracing::error!(
                            "Canonical MapManager mutex poisoned; stopping map update loop"
                        );
                        break;
                    };
                    let Ok(canonical_spawn_metadata) = canonical_spawn_metadata.lock() else {
                        tracing::error!(
                            "CanonicalSpawnMetadataLikeCpp mutex poisoned; stopping map update loop"
                        );
                        break;
                    };
                    let epoch = session_plan.plan.epoch_like_cpp();
                    if manager.tick_coordination_like_cpp()
                        != wow_map::MapTickCoordinationStateLikeCpp::AwaitingSessions(epoch)
                    {
                        manager.abandon_tick_like_cpp(session_plan.plan);
                        None
                    } else {
                        let prelude = prepare_map_recovery_prelude(
                            &mut manager,
                            session_plan.plan,
                            &mut respawn_condition_scheduler,
                            &canonical_spawn_metadata,
                            condition_store.as_ref(),
                            map_store.as_ref(),
                            &loaded_grid_creature_respawn_caches,
                        )
                        .expect("the admitted map plan remains awaiting its Session phase");
                        let recovery_maps = player_recovery_pass_maps(&manager, &prelude);
                        Some((prelude, recovery_maps))
                    }
                };
                if let Some((prelude, recovery_maps)) = prepared {
                    let mut prelude = prelude;
                    submit_respawn_db_mutations(prelude.summary_mut(), &respawn_db_writer_tx);
                    Some((prelude, recovery_maps))
                } else {
                    None
                }
            };
            let Some((prelude, recovery_maps)) = prepared else {
                continue;
            };

            let recovery_summary = map_session_pass::run_player_recovery_passes(
                &recovery_maps,
                player_registry.as_ref(),
                coordinator_id,
                tick_epoch,
                prelude.plan().epoch_like_cpp(),
                prelude.plan().effective_diff_ms(),
                unix_time_ns,
                phase_ack_timeout,
            )
            .await;
            if std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some() {
                info!(
                    tick_epoch,
                    diff_ms = prelude.plan().effective_diff_ms(),
                    raw_diff_ms = diff_ms,
                    raw_now_unix_ns = unix_time_ns,
                    participants = recovery_summary.participants,
                    requested = recovery_summary.requested,
                    completed = recovery_summary.completed,
                    revoked_before_start = recovery_summary.revoked_before_start,
                    refused_before_start = recovery_summary.refused_before_start,
                    send_failed = recovery_summary.send_failed,
                    unaddressable = recovery_summary.unaddressable,
                    unresolved_after_start = recovery_summary.unresolved_after_start,
                    blocks_tick_tail = recovery_summary.blocks_tick_tail,
                    stalled_ms = recovery_summary.stalled_ms,
                    "RUST_DEATH_TIMER player_recovery_pass"
                );
            }
            if !recovery_summary.quiescent_like_cpp() {
                record_unresolved_permits(
                    &mut unresolved_phase_permits,
                    recovery_summary.unresolved_permits,
                );
                tracing::error!(
                    tick_epoch,
                    unresolved_after_start = recovery_summary.unresolved_after_start,
                    "Abandoning the canonical map tick: an admitted Player recovery pass left live effects"
                );
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(prelude.into_plan());
                }
                if stop_after_tick {
                    break;
                }
                continue;
            }
            if recovery_summary.blocks_tick_tail {
                tracing::error!(
                    tick_epoch,
                    completed_recovery_passes = recovery_summary.completed,
                    "Abandoning the canonical map tick: a Player recovery pass reported unavailable"
                );
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(prelude.into_plan());
                }
                if stop_after_tick {
                    break;
                }
                continue;
            }
            if active_session_registry.is_shutting_down_like_cpp() && !stop_after_tick {
                if let Ok(mut manager) = map_manager.lock() {
                    manager.abandon_tick_like_cpp(prelude.into_plan());
                }
                continue;
            }

            // Snapshot Creature inputs only after every admitted Recovery
            // pass has reached a terminal boundary. No guard crosses delivery.
            let creature_inputs = canonical_creature_runtime
                .as_ref()
                .map(|runtime| runtime.collect_inputs_like_cpp(&map_manager, &player_registry));
            let creature_phases = if let (Some(runtime), Some(inputs)) = (
                canonical_creature_runtime.as_mut(),
                creature_inputs.as_ref(),
            ) {
                match runtime
                    .run_with_native_death(
                        &map_manager,
                        prelude.plan(),
                        coordinator_id,
                        tick_epoch,
                        &player_registry,
                        phase_ack_timeout,
                        inputs,
                        map_store.as_ref(),
                        now,
                        &respawn_db_writer_tx,
                        &respawn_db_mutation_order,
                    )
                    .await
                {
                    Ok(outcome) => Some(outcome),
                    Err(failure) => {
                        tracing::error!(
                            reason = failure.reason,
                            "Abandoning Map tick after required combat work failed"
                        );
                        unresolved_native_death = failure.native_handle;
                        record_unresolved_permits(
                            &mut unresolved_phase_permits,
                            failure.unresolved_permit,
                        );
                        if let Ok(mut manager) = map_manager.lock() {
                            manager.abandon_tick_like_cpp(prelude.into_plan());
                        }
                        if stop_after_tick {
                            break;
                        }
                        continue;
                    }
                }
            } else {
                None
            };
            let creature_tick_diff_ms = prelude.plan().effective_diff_ms();
            let (
                tick_summary,
                creature_phases,
                instance_expiry_updates,
                mut creature_module_events,
            ) = {
                let _respawn_db_mutation_order = respawn_db_mutation_order
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let Ok(mut manager) = map_manager.lock() else {
                    tracing::error!(
                        "Canonical MapManager mutex poisoned; stopping map update loop"
                    );
                    break;
                };
                let Ok(canonical_spawn_metadata) = canonical_spawn_metadata.lock() else {
                    tracing::error!(
                        "CanonicalSpawnMetadataLikeCpp mutex poisoned; stopping map update loop"
                    );
                    break;
                };
                if std::env::var_os("RUSTYCORE_CREATURE_MELEE_TRACE").is_some()
                    && creature_phases.is_some()
                {
                    for participant in prelude.plan().updated_maps_like_cpp() {
                        let key = participant.key;
                        let Some(managed_map) = manager.find_map(key.map_id, key.instance_id)
                        else {
                            continue;
                        };
                        let map = managed_map.map();
                        for creature_guid in map
                            .object_update_plan_for_current_tick_like_cpp(creature_tick_diff_ms)
                            .update_guids
                        {
                            let Some(creature) = map.get_typed_creature(creature_guid) else {
                                continue;
                            };
                            let ai = creature.ai_ownership();
                            let can_swing = creature.can_swing();
                            if ai.combat_target.is_none() && !can_swing {
                                continue;
                            }
                            let victim_player_health = ai.combat_target.and_then(|guid| {
                                map.get_typed_player(guid)
                                    .map(|player| player.unit().data().health)
                            });
                            info!(
                                map_id = key.map_id,
                                instance_id = key.instance_id,
                                creature_guid = ?creature_guid,
                                runtime_elapsed_ms = creature.runtime_elapsed_ms_like_cpp(),
                                last_swing_ms = ai.last_swing_ms,
                                swing_timer_ms = ai.swing_timer_ms,
                                combat_target = ?ai.combat_target,
                                ai_state = ?creature.ai_state(),
                                can_swing,
                                victim_player_health = ?victim_player_health,
                                "RUST_CREATURE_MELEE admitted_creature"
                            );
                        }
                    }
                }
                let mut tick_summary = {
                    continue_map_recovery_prelude(
                        &mut manager,
                        prelude,
                        &canonical_spawn_metadata,
                        map_store.as_ref(),
                        &loaded_grid_creature_respawn_caches,
                        None,
                    )
                };
                let instance_expiry_updates = manager.take_last_instance_expiry_updates_like_cpp();
                let creature_module_events = manager.drain_creature_lifecycle_events_like_cpp();
                drop(canonical_spawn_metadata);
                drop(manager);

                if let Some(summary) = tick_summary.as_mut() {
                    let mut reconciled_players = BTreeSet::new();
                    for (map_id, instance_id, owner_guid, target_guid) in
                        summary.expired_pvp_combat_refs.drain(..)
                    {
                        let Ok(map_id) = u16::try_from(map_id) else {
                            continue;
                        };
                        for player_guid in [owner_guid, target_guid] {
                            if !reconciled_players.insert((map_id, instance_id, player_guid)) {
                                continue;
                            }
                            let Some(recipient) = player_registry.runtime_recipient(player_guid)
                            else {
                                continue;
                            };
                            let command =
                                wow_world::session::mailbox::ReconcilePvpCombatExpiryLikeCppCommand {
                                    player_guid,
                                    map_id,
                                    instance_id,
                                };
                            player_registry
                                .publish_current_pvp_combat_expiry(recipient.registration, command);
                        }
                    }
                    submit_respawn_db_mutations(summary, &respawn_db_writer_tx);
                }
                // Creature lifecycle intents were submitted before its awaited
                // Player combat callbacks. P3 GameObject statements use distinct
                // (type, spawnId) keys and retain the writer's per-key order.

                (
                    tick_summary,
                    creature_phases,
                    instance_expiry_updates,
                    creature_module_events,
                )
            };

            // C++ `Creature::Update` publishes as it runs, before the map's
            // `SendObjectUpdates`; the deferred creature output goes first.
            if let Some(phases) = creature_phases.as_ref() {
                let delivery = deliver_canonical_creature_phases_like_cpp(phases, &player_registry);
                if let Some(rt) = canonical_creature_runtime.as_ref()
                    && let Some(texts) = rt.creature_texts.as_ref()
                {
                    let group_snaps: std::cell::OnceCell<Vec<_>> = std::cell::OnceCell::new();
                    let get_groups = || {
                        group_snaps
                            .get_or_init(|| {
                                rt.group_registry
                                    .as_ref()
                                    .map(|gr| gr.snapshots())
                                    .unwrap_or_default()
                            })
                            .as_slice()
                    };
                    let _ = wow_world::session::deliver_admitted_creature_lifecycle_talks_like_cpp(
                        phases,
                        texts,
                        &map_manager,
                        &player_registry,
                        |g| {
                            get_groups()
                                .iter()
                                .find(|grp| grp.members.contains(&g))
                                .and_then(|grp| grp.members.first().copied())
                        },
                        |g| {
                            get_groups()
                                .iter()
                                .find(|grp| grp.members.contains(&g) && grp.is_lfg_group_like_cpp())
                                .map(|grp| wow_core::ObjectGuid::create_group(grp.group_guid))
                        },
                        None,
                    );
                }
                debug!(
                    executed = phases.executed_like_cpp(),
                    tick_epoch,
                    diff_ms = creature_tick_diff_ms,
                    clock_advanced_ms = phases.clock_advanced_ms,
                    swings_ready = phases.melee.swings_ready,
                    melee_precondition_rejections = phases.melee.melee_precondition_rejections,
                    melee_range_rejections = phases.melee.melee_range_rejections,
                    melee_facing_rejections = phases.melee.melee_facing_rejections,
                    attacker_state_rejections = phases.melee.attacker_state_rejections,
                    attacker_incarnation_rejections = phases.melee.attacker_incarnation_rejections,
                    melee_los_rejections = phases.melee.melee_los_rejections,
                    canonical_hits = phases.melee.canonical_hits,
                    canonical_creature_hits = phases.melee.canonical_creature_hits,
                    melee_outcomes_unrepresented = phases.melee.melee_outcomes_unrepresented,
                    player_melee_commands = delivery.player_melee.candidates_queued,
                    lifecycle_refresh_commands = delivery.lifecycle.candidates_queued,
                    movement_commands = delivery.movement.candidates_queued,
                    aggro_commands = delivery.aggro.candidates_queued,
                    aggro_plan_commands = delivery.aggro_plan.candidates_queued,
                    spell_plan_commands = delivery.spell_plan.candidates_queued,
                    melee_commands = delivery.melee.candidates_queued,
                    melee_plan_commands = delivery.melee_plan.candidates_queued,
                    "Canonical creature tick owner delivered its deferred output outside map guards"
                );
            }

            if let Some(summary) = tick_summary.as_ref() {
                super::super::delivery::deliver_runtime_plan_like_cpp(
                    &summary.relocation_combat,
                    &player_registry,
                );
                super::super::delivery::deliver_creature_attack_stop_commands_like_cpp(
                    &summary.relocation_exits,
                    &player_registry,
                );
                deferred_visibility::deliver_directed_object_destroy_like_cpp(
                    &summary.object_visibility_destroys,
                    &player_registry,
                );
                deferred_visibility::deliver_deferred_player_visibility_like_cpp(
                    &summary.player_visibility_refresh_intents,
                    &player_registry,
                );
                let object_values_delivery = deliver_canonical_map_object_values_updates_like_cpp(
                    &summary.object_values_updates,
                    &player_registry,
                );
                if object_values_delivery.updates_seen > 0
                    && (object_values_delivery.candidates_queued > 0
                        || object_values_delivery.send_failed > 0)
                {
                    debug!(
                        updates_seen = object_values_delivery.updates_seen,
                        candidates_seen = object_values_delivery.candidates_seen,
                        candidates_queued = object_values_delivery.candidates_queued,
                        candidates_skipped_wrong_map =
                            object_values_delivery.candidates_skipped_wrong_map,
                        candidates_skipped_wrong_instance =
                            object_values_delivery.candidates_skipped_wrong_instance,
                        candidates_skipped_not_in_world =
                            object_values_delivery.candidates_skipped_not_in_world,
                        candidates_skipped_not_visible =
                            object_values_delivery.candidates_skipped_not_visible,
                        send_failed = object_values_delivery.send_failed,
                        "Canonical Map::SendObjectUpdates VALUES fanout completed outside map guards"
                    );
                }
            }

            deliver_instance_map_expiry_updates_like_cpp(
                &instance_expiry_updates,
                &player_registry,
            );

            if area_trigger_sweep_summary.loaded_grid_primary_records > 0
                || area_trigger_sweep_summary.load_record_missing > 0
                || area_trigger_sweep_summary.add_to_map_errors > 0
            {
                debug!(
                    maps_evaluated = area_trigger_sweep_summary.maps_evaluated,
                    loaded_grids_evaluated = area_trigger_sweep_summary.loaded_grids_evaluated,
                    metadata_entries = area_trigger_sweep_summary.metadata_entries,
                    skipped_already_loaded = area_trigger_sweep_summary.skipped_already_loaded,
                    skipped_should_not_spawn = area_trigger_sweep_summary.skipped_should_not_spawn,
                    stale_index_entries = area_trigger_sweep_summary.stale_index_entries,
                    skipped_difficulty_mismatch =
                        area_trigger_sweep_summary.skipped_difficulty_mismatch,
                    load_record_missing = area_trigger_sweep_summary.load_record_missing,
                    loaded_grid_primary_records =
                        area_trigger_sweep_summary.loaded_grid_primary_records,
                    add_to_map_errors = area_trigger_sweep_summary.add_to_map_errors,
                    "C++ ObjectGridLoader AreaTrigger loaded-grid sweep materialized canonical AreaTrigger records for already-loaded grids; ObjectAccessor/fanout/scripts/actions/dynamic-tree runtime remain pending"
                );
            }

            let event_now = Instant::now();
            let forced_game_event_update =
                wow_world_core::game_event_runtime_bridge::take_force_game_event_update_requested_like_cpp()
                    || has_pending_manual_game_event_outcomes_like_cpp();
            if !stop_after_tick
                && (game_event_scheduler.is_due(event_now) || forced_game_event_update)
            {
                let event_due_lag = game_event_scheduler.due_lag(event_now);
                let current_time_secs = current_unix_time_secs_like_cpp();
                let manual_outcomes = drain_manual_game_event_outcomes_like_cpp();
                let (game_event_outcome, active_event_ids, mut db_bridge_summary) = {
                    let Ok(mut canonical_spawn_metadata) = canonical_spawn_metadata.lock() else {
                        tracing::error!(
                            "CanonicalSpawnMetadataLikeCpp mutex poisoned during GameEvent update; stopping map update loop"
                        );
                        break;
                    };
                    let mut outcome = canonical_spawn_metadata
                        .update_game_events_with_catalog_conditions_like_cpp(
                            current_time_secs,
                            true,
                        );
                    for manual in manual_outcomes {
                        outcome.start_outcomes.extend(manual.start_outcomes);
                        outcome.stop_outcomes.extend(manual.stop_outcomes);
                    }
                    game_event_scheduler
                        .set_interval_and_reset(event_now, outcome.next_update_delay_millis);
                    let db_bridge_summary =
                        materialize_game_event_world_event_state_db_bridge_like_cpp(
                            &outcome,
                            &canonical_spawn_metadata,
                        );
                    let active_event_ids = canonical_spawn_metadata
                        .game_event_active_set_like_cpp()
                        .active_event_ids_like_cpp()
                        .collect::<Vec<_>>();
                    (outcome, active_event_ids, db_bridge_summary)
                };
                warn_about_sync_queries_scope_like_cpp(async {
                    let ops = std::mem::take(&mut db_bridge_summary.operations);
                    let mutations = ops.iter().map(|op| op.mutation.clone()).collect();
                    if game_event_db_writer_tx
                        .submit_mutations_like_cpp(mutations)
                        .is_err()
                    {
                        for op in &ops {
                            match op.kind {
                                super::GameEventWorldEventStateDbOperationKindLikeCpp::Save => {
                                    db_bridge_summary.saves_failed += 1;
                                }
                                super::GameEventWorldEventStateDbOperationKindLikeCpp::Delete => {
                                    if op.delete_world_event_state {
                                        db_bridge_summary.deletes_failed += 1;
                                    }
                                    if op.delete_condition_saves {
                                        db_bridge_summary.condition_delete_rows_failed += 1;
                                    }
                                }
                            }
                        }
                        tracing::error!(
                            dropped = ops.len(),
                            "Async game-event DB writer stopped before world-event state submission"
                        );
                    }
                })
                .await;
                let mut side_effect_summary = {
                    let Ok(mut manager) = map_manager.lock() else {
                        tracing::error!(
                            "Canonical MapManager mutex poisoned during GameEvent side effects; stopping map update loop"
                        );
                        break;
                    };
                    let Ok(mut canonical_spawn_metadata) = canonical_spawn_metadata.lock() else {
                        tracing::error!(
                            "CanonicalSpawnMetadataLikeCpp mutex poisoned during GameEvent side effects; stopping map update loop"
                        );
                        break;
                    };
                    let Ok(mut world_state_mgr) = world_state_mgr.lock() else {
                        tracing::error!(
                            "WorldStateMgrLikeCpp mutex poisoned during GameEvent side effects; stopping map update loop"
                        );
                        break;
                    };
                    let summary = consume_game_event_live_update_side_effects_like_cpp(
                        &mut manager,
                        &mut canonical_spawn_metadata,
                        &loaded_grid_creature_respawn_caches,
                        Some(battlemaster_list_store.as_ref()),
                        Some(&mut world_state_mgr),
                        Some(player_registry.as_ref()),
                        &active_event_ids,
                        &game_event_outcome,
                        game_event_scheduler.config_event_announce_like_cpp(),
                    );
                    creature_module_events
                        .extend(manager.drain_creature_lifecycle_events_like_cpp());
                    summary
                };
                warn_about_sync_queries_scope_like_cpp(async {
                    let deletes = std::mem::take(
                        &mut side_effect_summary.reset_event_seasonal_quest_db_deletes,
                    );
                    let mutations = deletes.into_iter().map(|del| del.mutation).collect();
                    if let Err(dropped) =
                        game_event_db_writer_tx.submit_mutations_like_cpp(mutations)
                    {
                        side_effect_summary
                            .reset_event_seasonal_quests_character_db_delete_failed +=
                            dropped.len();
                        tracing::error!(
                            dropped = dropped.len(),
                            "Async game-event DB writer stopped before seasonal-quest DB delete submission"
                        );
                    }
                })
                .await;
                fanout_reset_event_seasonal_quests_to_player_sessions_after_db_delete_like_cpp(
                    Some(player_registry.as_ref()),
                    &mut side_effect_summary,
                );
                debug!(
                    scanned_event_ids = game_event_outcome.scanned_event_ids.len(),
                    queued_activation_event_ids =
                        game_event_outcome.queued_activation_event_ids.len(),
                    queued_deactivation_event_ids =
                        game_event_outcome.queued_deactivation_event_ids.len(),
                    start_outcomes = game_event_outcome.start_outcomes.len(),
                    stop_outcomes = game_event_outcome.stop_outcomes.len(),
                    negative_spawn_event_ids = game_event_outcome.negative_spawn_event_ids.len(),
                    world_nextphase_finished = game_event_outcome.world_nextphase_finished.len(),
                    world_conditions_save_requested =
                        game_event_outcome.world_conditions_save_requested.len(),
                    game_event_db_saves_queued = db_bridge_summary.saves_queued,
                    game_event_db_saves_executed = db_bridge_summary.saves_executed,
                    game_event_db_saves_failed = db_bridge_summary.saves_failed,
                    game_event_db_saves_skipped_event_id_out_of_range =
                        db_bridge_summary.saves_skipped_event_id_out_of_range,
                    game_event_db_saves_skipped_missing_event =
                        db_bridge_summary.saves_skipped_missing_event,
                    game_event_db_deletes_queued = db_bridge_summary.deletes_queued,
                    game_event_db_deletes_executed = db_bridge_summary.deletes_executed,
                    game_event_db_deletes_failed = db_bridge_summary.deletes_failed,
                    game_event_db_deletes_skipped_event_id_out_of_range =
                        db_bridge_summary.deletes_skipped_event_id_out_of_range,
                    game_event_db_condition_delete_rows_queued =
                        db_bridge_summary.condition_delete_rows_queued,
                    game_event_db_condition_delete_rows_executed =
                        db_bridge_summary.condition_delete_rows_executed,
                    game_event_db_condition_delete_rows_failed =
                        db_bridge_summary.condition_delete_rows_failed,
                    invalid_check_outcomes = game_event_outcome.invalid_check_outcomes.len(),
                    invalid_next_check_outcomes =
                        game_event_outcome.invalid_next_check_outcomes.len(),
                    event_evaluated_unix_secs = current_time_secs,
                    event_due_lag_ms = event_due_lag.as_millis() as u64,
                    event_processing_ms = event_now.elapsed().as_millis() as u64,
                    next_update_delay_millis = game_event_outcome.next_update_delay_millis,
                    side_effect_actions = side_effect_summary.actions.len(),
                    spawn_actions = side_effect_summary.spawn_actions,
                    unspawn_actions = side_effect_summary.unspawn_actions,
                    announce_event_actions = side_effect_summary.announce_event_actions,
                    announce_event_send_queued = side_effect_summary.announce_event_send_queued,
                    change_equip_or_model_actions =
                        side_effect_summary.change_equip_or_model_actions,
                    change_equip_or_model_records_seen =
                        side_effect_summary.change_equip_or_model_records_seen,
                    change_equip_or_model_records_applied =
                        side_effect_summary.change_equip_or_model_records_applied,
                    change_equip_or_model_maps_matched =
                        side_effect_summary.change_equip_or_model_maps_matched,
                    change_equip_or_model_live_creatures_mutated =
                        side_effect_summary.change_equip_or_model_live_creatures_mutated,
                    change_equip_or_model_model_validation_unavailable =
                        side_effect_summary.change_equip_or_model_model_validation_unavailable,
                    update_event_quests_actions = side_effect_summary.update_event_quests_actions,
                    update_event_quests_creature_records_seen =
                        side_effect_summary.update_event_quests_creature_records_seen,
                    update_event_quests_gameobject_records_seen =
                        side_effect_summary.update_event_quests_gameobject_records_seen,
                    update_event_quests_creature_inserted =
                        side_effect_summary.update_event_quests_creature_inserted,
                    update_event_quests_gameobject_inserted =
                        side_effect_summary.update_event_quests_gameobject_inserted,
                    update_event_quests_creature_removed =
                        side_effect_summary.update_event_quests_creature_removed,
                    update_event_quests_gameobject_removed =
                        side_effect_summary.update_event_quests_gameobject_removed,
                    update_event_quests_creature_remove_misses =
                        side_effect_summary.update_event_quests_creature_remove_misses,
                    update_event_quests_gameobject_remove_misses =
                        side_effect_summary.update_event_quests_gameobject_remove_misses,
                    update_event_quests_creature_skipped_active_other_event =
                        side_effect_summary.update_event_quests_creature_skipped_active_other_event,
                    update_event_quests_gameobject_skipped_active_other_event = side_effect_summary
                        .update_event_quests_gameobject_skipped_active_other_event,
                    update_world_states_actions = side_effect_summary.update_world_states_actions,
                    update_world_states_no_holiday =
                        side_effect_summary.update_world_states_no_holiday,
                    update_world_states_missing_event =
                        side_effect_summary.update_world_states_missing_event,
                    update_world_states_holiday_lookup_unrepresented =
                        side_effect_summary.update_world_states_holiday_lookup_unrepresented,
                    update_npc_flags_actions = side_effect_summary.update_npc_flags_actions,
                    update_npc_flags_records_seen =
                        side_effect_summary.update_npc_flags_records_seen,
                    update_npc_flags_maps_matched =
                        side_effect_summary.update_npc_flags_maps_matched,
                    update_npc_flags_live_creatures_mutated =
                        side_effect_summary.update_npc_flags_live_creatures_mutated,
                    update_npc_flags2_applied = side_effect_summary.update_npc_flags2_applied,
                    update_npc_vendor_actions = side_effect_summary.update_npc_vendor_actions,
                    update_npc_vendor_records_seen =
                        side_effect_summary.update_npc_vendor_records_seen,
                    update_npc_vendor_items_added =
                        side_effect_summary.update_npc_vendor_items_added,
                    update_npc_vendor_items_removed =
                        side_effect_summary.update_npc_vendor_items_removed,
                    update_npc_vendor_missing_event_buckets =
                        side_effect_summary.update_npc_vendor_missing_event_buckets,
                    update_npc_vendor_remove_misses =
                        side_effect_summary.update_npc_vendor_remove_misses,
                    update_npc_vendor_no_match = side_effect_summary.update_npc_vendor_no_match,
                    reset_event_seasonal_quests_actions =
                        side_effect_summary.reset_event_seasonal_quests_actions,
                    reset_event_seasonal_quests_character_db_delete_executed = side_effect_summary
                        .reset_event_seasonal_quests_character_db_delete_executed,
                    reset_event_seasonal_quests_character_db_delete_failed =
                        side_effect_summary.reset_event_seasonal_quests_character_db_delete_failed,
                    "WUPDATE_EVENTS cycle complete: applied live GameEvent spawn/unspawn, localized REALM announcements, world states, SmartAI dispatch, NPC flags/vendor/quest updates, and seasonal quest resets"
                );
            }

            if let Some(summary) = tick_summary {
                debug!(
                    maps_evaluated = summary.maps_evaluated,
                    outcomes = summary.outcomes,
                    applied_set_inactive = summary.applied_set_inactive,
                    planned_spawn = summary.planned_spawn,
                    condition_spawn_executed_loaded_grid_spawns =
                        summary.condition_spawn_executed_loaded_grid_spawns,
                    condition_spawn_blocked_loaded_grid_spawn_loads =
                        summary.condition_spawn_blocked_loaded_grid_spawn_loads,
                    condition_spawn_blocked_loaded_grid_creature_loads =
                        summary.condition_spawn_blocked_loaded_grid_creature_loads,
                    condition_spawn_blocked_loaded_grid_gameobject_loads =
                        summary.condition_spawn_blocked_loaded_grid_gameobject_loads,
                    condition_spawn_blocked_loaded_grid_spawn_add_to_map =
                        summary.condition_spawn_blocked_loaded_grid_spawn_add_to_map,
                    condition_spawn_load_plan_count = summary.condition_spawn_load_plan_count,
                    condition_spawn_unsupported_spawn_types =
                        summary.condition_spawn_unsupported_spawn_types,
                    condition_spawn_skipped_respawn_timer_active =
                        summary.condition_spawn_skipped_respawn_timer_active,
                    condition_spawn_skipped_live_object_active =
                        summary.condition_spawn_skipped_live_object_active,
                    condition_spawn_skipped_unloaded_grid =
                        summary.condition_spawn_skipped_unloaded_grid,
                    condition_spawn_skipped_difficulty_mismatch =
                        summary.condition_spawn_skipped_difficulty_mismatch,
                    planned_despawn = summary.planned_despawn,
                    despawn_executed = summary.despawn_executed,
                    despawn_objects_removed = summary.despawn_objects_removed,
                    despawn_respawn_timers_removed = summary.despawn_respawn_timers_removed,
                    despawn_blocked_missing_group = summary.despawn_blocked_missing_group,
                    despawn_blocked_system_group = summary.despawn_blocked_system_group,
                    despawn_unsupported_live_types = summary.despawn_unsupported_live_types,
                    despawn_respawn_timer_unsupported_types =
                        summary.despawn_respawn_timer_unsupported_types,
                    despawn_stale_index_entries = summary.despawn_stale_index_entries,
                    despawn_remove_errors = summary.despawn_remove_errors,
                    respawn_deleted_inactive_spawn_group =
                        summary.respawn_deleted_inactive_spawn_group,
                    respawn_deleted_live_object_blocker =
                        summary.respawn_deleted_live_object_blocker,
                    respawn_processed_pool_timers = summary.respawn_processed_pool_timers,
                    respawn_processed_unloaded_grid_respawns =
                        summary.respawn_processed_unloaded_grid_respawns,
                    respawn_executed_loaded_grid_respawns =
                        summary.respawn_executed_loaded_grid_respawns,
                    respawn_blocked_loaded_grid_respawn_loads =
                        summary.respawn_blocked_loaded_grid_respawn_loads,
                    respawn_blocked_loaded_grid_respawn_add_to_map =
                        summary.respawn_blocked_loaded_grid_respawn_add_to_map,
                    respawn_pool_update_plans = summary.respawn_pool_update_plans,
                    respawn_blocked_pool_plan_errors = summary.respawn_blocked_pool_plan_errors,
                    respawn_blocked_missing_spawn_data = summary.respawn_blocked_missing_spawn_data,
                    respawn_blocked_pool_runtime = summary.respawn_blocked_pool_runtime,
                    respawn_blocked_do_respawn_runtime = summary.respawn_blocked_do_respawn_runtime,
                    respawn_blocked_linked_respawn_non_future =
                        summary.respawn_blocked_linked_respawn_non_future,
                    respawn_blocked_unsupported_spawn_type =
                        summary.respawn_blocked_unsupported_spawn_type,
                    respawn_db_delete_queued = summary.respawn_db_delete_queued,
                    respawn_db_delete_executed = summary.respawn_db_delete_executed,
                    respawn_db_delete_failed = summary.respawn_db_delete_failed,
                    respawn_db_delete_skipped_non_world_map =
                        summary.respawn_db_delete_skipped_non_world_map,
                    respawn_db_delete_skipped_instanceable_map =
                        summary.respawn_db_delete_skipped_instanceable_map,
                    respawn_db_delete_skipped_invalid_map_id =
                        summary.respawn_db_delete_skipped_invalid_map_id,
                    respawn_db_save_queued = summary.respawn_db_save_queued,
                    respawn_db_save_executed = summary.respawn_db_save_executed,
                    respawn_db_save_failed = summary.respawn_db_save_failed,
                    respawn_db_save_skipped_non_world_map =
                        summary.respawn_db_save_skipped_non_world_map,
                    respawn_db_save_skipped_instanceable_map =
                        summary.respawn_db_save_skipped_instanceable_map,
                    respawn_db_save_skipped_invalid_map_id =
                        summary.respawn_db_save_skipped_invalid_map_id,
                    "C++ respawn-check timer fired; executed safe ProcessRespawns composite zero-delete branches plus linked future reschedules, live pooled timer UpdatePool Spawn1Object/ReSpawn1Object loaded-grid spawns, safe DoRespawn unloaded-grid early-return timer removals, map-local SpawnGroupDespawn condition-failure side effects, and bounded loaded-grid SpawnGroupSpawn condition loads; submitted DEL_RESPAWN/REP_RESPAWN side effects to the shared async DB writer outside the MapManager lock; full SpawnGroupSpawn AreaTrigger/ObjectAccessor/fanout/scripts/AI remain pending"
                );
            }

            world_module_hooks.creature_events_like_cpp(now, &creature_module_events);
            world_module_hooks.update_like_cpp(now, diff_ms, tick_epoch);

            if stop_after_tick {
                break;
            }
        }
        drop(game_event_db_writer_tx);
        drain_game_event_db_writer_like_cpp(game_event_db_writer_handle).await;
    })
}

fn record_unresolved_permits(
    dst: &mut Vec<(
        Arc<wow_world::session::mailbox::SessionPhasePermitLikeCpp>,
        Instant,
    )>,
    permits: impl IntoIterator<Item = Arc<wow_world::session::mailbox::SessionPhasePermitLikeCpp>>,
) {
    let now = Instant::now();
    dst.extend(permits.into_iter().map(|permit| (permit, now)));
}

fn submit_respawn_db_mutations(
    summary: &mut super::super::tick_summary::CanonicalSpawnGroupConditionTickSummaryLikeCpp,
    writer: &RespawnDbWriterSenderLikeCpp,
) {
    for (restock, ack) in summary.chest_money_restocks.drain(..) {
        if writer
            .submit(
                restock,
                Some(RespawnDbMutationAckLikeCpp::ChestRestock(ack)),
            )
            .is_err()
        {
            tracing::error!("Shared database writer stopped before chest restock submission");
        }
    }
    for save in summary.respawn_db_saves.drain(..) {
        if writer.send(save.mutation).is_err() {
            summary.respawn_db_save_failed += 1;
            tracing::error!(
                "Shared respawn DB writer stopped before canonical REP_RESPAWN submission"
            );
        }
    }
    // A timer can be created and consumed in one canonical update. Submit
    // deletes last so the final state wins within this respawn phase.
    for delete in summary.respawn_db_deletes.drain(..) {
        if writer.send(delete.mutation).is_err() {
            summary.respawn_db_delete_failed += 1;
            tracing::error!(
                "Shared respawn DB writer stopped before canonical DEL_RESPAWN submission"
            );
        }
    }
}

#[cfg(test)]
#[path = "update_loop_tests.rs"]
mod tests;
