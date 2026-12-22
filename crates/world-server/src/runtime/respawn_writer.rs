use super::*;

pub(crate) type RespawnDbMutationKeyLikeCpp = RespawnPersistenceMutationKeyLikeCpp;
pub(crate) type SharedRespawnDbMutationOrderLikeCpp = Arc<Mutex<()>>;
pub(crate) type SharedRespawnDbProducerStopLikeCpp = Arc<AtomicBool>;

#[derive(Debug, Default)]
pub(crate) struct RespawnDbMailboxStateLikeCpp {
    pub(crate) queue: RespawnDbRetryQueueLikeCpp,
    pub(crate) closed: bool,
}

/// Producer-visible, latest-per-spawn mailbox for respawn persistence.
///
/// Producers coalesce synchronously before waking the DB writer, so a slow or
/// unavailable CharacterDatabase cannot create an unbounded event backlog.
/// The retained domain is bounded by distinct spawn keys with pending durable
/// state; repeated REP/DEL operations for one key always replace each other.
#[derive(Debug, Default)]
pub(crate) struct RespawnDbMailboxLikeCpp {
    pub(crate) state: Mutex<RespawnDbMailboxStateLikeCpp>,
    pub(crate) notify: Notify,
}

impl RespawnDbMailboxLikeCpp {
    pub(crate) fn close_like_cpp(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        state.queue.make_all_due(Instant::now());
        drop(state);
        self.notify.notify_one();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RespawnDbSubmitErrorLikeCpp {
    Closed,
}

#[derive(Debug, Clone)]
pub(crate) struct RespawnDbWriterSenderLikeCpp {
    pub(crate) mailbox: Arc<RespawnDbMailboxLikeCpp>,
}

impl RespawnDbWriterSenderLikeCpp {
    pub(crate) fn new_like_cpp() -> Self {
        Self {
            mailbox: Arc::new(RespawnDbMailboxLikeCpp::default()),
        }
    }

    pub(crate) fn send(
        &self,
        mutation: RespawnPersistenceMutationLikeCpp,
    ) -> std::result::Result<(), RespawnDbSubmitErrorLikeCpp> {
        self.submit(mutation, None)
    }

    pub(crate) fn submit(
        &self,
        mutation: RespawnPersistenceMutationLikeCpp,
        ack: Option<RespawnDbMutationAckLikeCpp>,
    ) -> std::result::Result<(), RespawnDbSubmitErrorLikeCpp> {
        let mut state = self
            .mailbox
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return Err(RespawnDbSubmitErrorLikeCpp::Closed);
        }
        match ack {
            Some(ack) => state.queue.enqueue_with_ack(mutation, Instant::now(), ack),
            None => {
                state.queue.enqueue_latest(mutation, Instant::now());
            }
        }
        drop(state);
        self.mailbox.notify.notify_one();
        Ok(())
    }

    pub(crate) fn close_like_cpp(&self) {
        self.mailbox.close_like_cpp();
    }
}

pub(crate) struct RespawnDbWriterTaskGuardLikeCpp {
    pub(crate) mailbox: Arc<RespawnDbMailboxLikeCpp>,
}

impl Drop for RespawnDbWriterTaskGuardLikeCpp {
    fn drop(&mut self) {
        // Reject further producer submissions if the supervised writer exits,
        // panics, or is aborted unexpectedly.
        self.mailbox.close_like_cpp();
    }
}

pub(crate) enum RespawnDbWriterPollLikeCpp {
    Attempt(RespawnDbAttemptLikeCpp),
    WaitForNotification,
    WaitUntil(Instant),
    Finished,
}

pub(crate) fn respawn_db_retry_delay(consecutive_failed_flushes: u32) -> Duration {
    let exponent = consecutive_failed_flushes.saturating_sub(1).min(31);
    let multiplier = 1_u32.checked_shl(exponent).unwrap_or(u32::MAX);
    RESPAWN_DB_RETRY_INITIAL_DELAY
        .saturating_mul(multiplier)
        .min(RESPAWN_DB_RETRY_MAX_DELAY)
}

pub(crate) async fn execute_respawn_db_attempt_like_cpp(
    attempt: RespawnDbAttemptLikeCpp,
    mailbox: &RespawnDbMailboxLikeCpp,
    respawn_persistence: &dyn RespawnPersistencePortLikeCpp,
) {
    if let RespawnPersistenceMutationOutcomeLikeCpp::Failed { reason } = respawn_persistence
        .execute_mutation_like_cpp(attempt.pending.mutation)
        .await
    {
        let key = attempt.key;
        let (object_type, spawn_id, map_id, instance_id, realm_id) = match key {
            RespawnPersistenceMutationKeyLikeCpp::Respawn(key) => (
                Some(key.object_type_raw),
                Some(key.spawn_id),
                Some(u32::from(key.map_id)),
                key.instance_id,
                None,
            ),
            RespawnPersistenceMutationKeyLikeCpp::RetireInstanceChestMoney {
                realm_id,
                map_id,
                instance_id,
            } => (None, None, Some(map_id), instance_id, Some(realm_id)),
        };
        let (retry_delay, failed_attempts) = mailbox
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .queue
            .retry_failed(attempt, Instant::now());
        warn!(
            error = %reason,
            object_type,
            spawn_id,
            map_id,
            instance_id,
            realm_id,
            retry_in_ms = retry_delay.as_millis(),
            failed_attempts,
            "Failed to persist respawn operation like C++; shared DB-writer retry deferred"
        );
    } else {
        for ack in attempt.pending.acknowledgements {
            match ack {
                RespawnDbMutationAckLikeCpp::ChestRestock(ack) => {
                    let _ = ack.set(true);
                }
                RespawnDbMutationAckLikeCpp::RetireInstanceChestMoney {
                    retired,
                    completion_tx,
                } => {
                    // Only a committed SQL result emits a release event. A
                    // failed attempt stays inside the retry queue and leaves
                    // the allocator's id fence intact.
                    let _ = completion_tx.send(retired);
                }
            }
        }
    }
}

pub(crate) fn spawn_respawn_db_writer_like_cpp(
    respawn_persistence: Arc<dyn RespawnPersistencePortLikeCpp>,
) -> (RespawnDbWriterSenderLikeCpp, tokio::task::JoinHandle<()>) {
    let sender = RespawnDbWriterSenderLikeCpp::new_like_cpp();
    let mailbox = Arc::clone(&sender.mailbox);
    let handle = tokio::spawn(async move {
        let _writer_guard = RespawnDbWriterTaskGuardLikeCpp {
            mailbox: Arc::clone(&mailbox),
        };

        loop {
            // Arm the notification before inspecting the mailbox. A producer
            // racing this check therefore leaves a permit instead of losing
            // the idle-writer wakeup.
            let notified = mailbox.notify.notified();
            let poll = {
                let mut state = mailbox
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let now = Instant::now();
                if let Some(attempt) = state.queue.take_due(now) {
                    RespawnDbWriterPollLikeCpp::Attempt(attempt)
                } else if state.closed && state.queue.pending_len() == 0 {
                    RespawnDbWriterPollLikeCpp::Finished
                } else if let Some(deadline) = state.queue.next_deadline() {
                    RespawnDbWriterPollLikeCpp::WaitUntil(deadline)
                } else {
                    RespawnDbWriterPollLikeCpp::WaitForNotification
                }
            };

            match poll {
                RespawnDbWriterPollLikeCpp::Attempt(attempt) => {
                    // Never hold the mailbox mutex across a database await.
                    // If a newer same-key operation arrives while this SQL is
                    // in flight, `retry_failed(...).or_insert(...)` preserves
                    // that newer operation instead of restoring stale state.
                    execute_respawn_db_attempt_like_cpp(
                        attempt,
                        mailbox.as_ref(),
                        respawn_persistence.as_ref(),
                    )
                    .await;
                }
                RespawnDbWriterPollLikeCpp::WaitForNotification => notified.await,
                RespawnDbWriterPollLikeCpp::WaitUntil(deadline) => {
                    tokio::select! {
                        _ = notified => {}
                        _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {}
                    }
                }
                RespawnDbWriterPollLikeCpp::Finished => break,
            }
        }
    });
    (sender, handle)
}

pub(crate) async fn stop_respawn_db_producer_like_cpp(
    task_name: &'static str,
    handle: &mut tokio::task::JoinHandle<()>,
    already_finished: bool,
) -> bool {
    if already_finished {
        return true;
    }

    match tokio::time::timeout(RESPAWN_DB_PRODUCER_STOP_TIMEOUT, &mut *handle).await {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            tracing::error!(task_name, %error, "Respawn DB producer task failed during shutdown");
            false
        }
        Err(_) => {
            // `spawn_blocking` cannot be force-cancelled. Aborting the outer
            // task prevents further async iterations; a still-running closure
            // may attempt a late mailbox submission, which explicit writer
            // close rejects before the separately bounded drain.
            handle.abort();
            tracing::error!(
                task_name,
                timeout_ms = RESPAWN_DB_PRODUCER_STOP_TIMEOUT.as_millis(),
                "Respawn DB producer shutdown timed out; abort requested and terminal error status required"
            );
            false
        }
    }
}

pub(crate) async fn drain_respawn_db_writer_like_cpp(
    handle: &mut tokio::task::JoinHandle<()>,
    already_finished: bool,
) -> bool {
    if already_finished {
        return false;
    }

    match tokio::time::timeout(RESPAWN_DB_WRITER_DRAIN_TIMEOUT, &mut *handle).await {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            tracing::error!(%error, "Shared respawn DB writer failed while draining");
            false
        }
        Err(_) => {
            tracing::error!(
                timeout_ms = RESPAWN_DB_WRITER_DRAIN_TIMEOUT.as_millis(),
                "Shared respawn DB writer drain timed out; aborting with persistence work still pending"
            );
            handle.abort();
            let _ = (&mut *handle).await;
            false
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PersistedRespawnTimesLikeCpp {
    pub(crate) by_map: BTreeMap<wow_map::MapKey, Vec<wow_map::RespawnInfoLikeCpp>>,
}

impl PersistedRespawnTimesLikeCpp {
    pub(crate) fn push(&mut self, key: wow_map::MapKey, info: wow_map::RespawnInfoLikeCpp) {
        self.by_map.entry(key).or_default().push(info);
    }

    pub(crate) fn for_map(&self, key: wow_map::MapKey) -> &[wow_map::RespawnInfoLikeCpp] {
        self.by_map.get(&key).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn maps_len(&self) -> usize {
        self.by_map.len()
    }

    pub(crate) fn respawns_len(&self) -> usize {
        self.by_map.values().map(Vec::len).sum()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PersistedRespawnLoadReportLikeCpp {
    pub(crate) rows: usize,
    pub(crate) loaded: usize,
    pub(crate) invalid_type: usize,
    pub(crate) unsupported_area_trigger: usize,
    pub(crate) missing_spawn_metadata: usize,
}

pub(crate) async fn load_persisted_respawn_times_like_cpp(
    respawn_persistence: &dyn RespawnPersistencePortLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
) -> Result<(
    PersistedRespawnTimesLikeCpp,
    PersistedRespawnLoadReportLikeCpp,
)> {
    let rows = match respawn_persistence.load_all_like_cpp().await {
        RespawnPersistenceLoadOutcomeLikeCpp::Loaded(rows) => rows,
        RespawnPersistenceLoadOutcomeLikeCpp::Failed { reason } => {
            bail!("failed to load persisted respawn times: {reason}")
        }
    };
    let mut snapshot = PersistedRespawnTimesLikeCpp::default();
    let mut report = PersistedRespawnLoadReportLikeCpp::default();

    for row in rows {
        if let Some((key, info)) =
            persisted_respawn_info_from_row_like_cpp(row, canonical_spawn_metadata, &mut report)
        {
            snapshot.push(key, info);
        }
    }

    Ok((snapshot, report))
}

pub(crate) fn persisted_respawn_info_from_row_like_cpp(
    row: RespawnPersistenceRowLikeCpp,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    report: &mut PersistedRespawnLoadReportLikeCpp,
) -> Option<(wow_map::MapKey, wow_map::RespawnInfoLikeCpp)> {
    report.rows += 1;
    let Ok(object_type_raw) = u8::try_from(row.object_type_raw) else {
        report.invalid_type += 1;
        return None;
    };
    let Some(object_type) = wow_map::SpawnObjectType::from_raw(object_type_raw) else {
        report.invalid_type += 1;
        return None;
    };
    if matches!(object_type, wow_map::SpawnObjectType::AreaTrigger) {
        report.unsupported_area_trigger += 1;
        return None;
    }

    let Some(spawn_data) = canonical_spawn_metadata
        .spawn_store()
        .spawn_data(object_type, row.spawn_id)
    else {
        report.missing_spawn_metadata += 1;
        return None;
    };

    report.loaded += 1;
    Some((
        wow_map::MapKey::new(row.map_id, row.instance_id),
        wow_map::RespawnInfoLikeCpp {
            object_type,
            spawn_id: row.spawn_id,
            entry: spawn_data.id,
            respawn_time: row.respawn_time,
            grid_id: wow_map::compute_grid_coord(
                spawn_data.spawn_point.x,
                spawn_data.spawn_point.y,
            )
            .get_id(),
        },
    ))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PersistedRespawnApplyReportLikeCpp {
    pub(crate) candidates: usize,
    pub(crate) inserted: usize,
    pub(crate) replaced_existing: usize,
    pub(crate) rejected_zero_spawn_id: usize,
    pub(crate) rejected_unsupported_type: usize,
    pub(crate) rejected_existing_sooner_or_equal: usize,
    pub(crate) skipped_non_world_map: usize,
    pub(crate) skipped_instanceable_map: usize,
}

pub(crate) fn apply_persisted_respawns_to_managed_map_like_cpp(
    managed_map: &mut wow_map::ManagedMap,
    persisted_respawn_times: &PersistedRespawnTimesLikeCpp,
    map_store: &wow_data::MapStore,
) -> PersistedRespawnApplyReportLikeCpp {
    let key = wow_map::MapKey::new(managed_map.map_id(), managed_map.instance_id());
    let respawns = persisted_respawn_times.for_map(key);
    let mut report = PersistedRespawnApplyReportLikeCpp {
        candidates: respawns.len(),
        ..PersistedRespawnApplyReportLikeCpp::default()
    };

    if !matches!(managed_map.kind(), wow_map::ManagedMapKind::World) {
        report.skipped_non_world_map = respawns.len();
        return report;
    }
    if map_store
        .get(managed_map.map_id())
        .is_some_and(|entry| entry.is_instanceable_like_cpp())
    {
        // C++ `Map::LoadRespawnTimes` returns immediately for every
        // `MapEntry::Instanceable()` map. `ManagedMapKind::World` alone is not
        // sufficient because garrisons are represented by that kind too.
        report.skipped_instanceable_map = respawns.len();
        return report;
    }

    for info in respawns {
        match managed_map
            .map_mut()
            .add_respawn_info_like_cpp(info.clone())
        {
            wow_map::AddRespawnInfoOutcomeLikeCpp::Inserted => report.inserted += 1,
            wow_map::AddRespawnInfoOutcomeLikeCpp::ReplacedExisting => {
                report.replaced_existing += 1
            }
            wow_map::AddRespawnInfoOutcomeLikeCpp::RejectedZeroSpawnId => {
                report.rejected_zero_spawn_id += 1;
            }
            wow_map::AddRespawnInfoOutcomeLikeCpp::RejectedUnsupportedType => {
                report.rejected_unsupported_type += 1;
            }
            wow_map::AddRespawnInfoOutcomeLikeCpp::RejectedExistingSoonerOrEqual => {
                report.rejected_existing_sooner_or_equal += 1;
            }
        }
    }

    report
}

pub(crate) fn install_canonical_spawn_group_initializer_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: SharedCanonicalSpawnMetadataLikeCpp,
    condition_store: Arc<wow_data::ConditionEntriesByTypeStore>,
    persisted_respawn_times: Arc<PersistedRespawnTimesLikeCpp>,
    map_store: Arc<wow_data::MapStore>,
) {
    manager.set_spawn_group_initializer_like_cpp(move |managed_map| {
        let map_id = managed_map.map_id();
        let instance_id = managed_map.instance_id();
        let difficulty_id = u32::from(managed_map.map().spawn_mode());
        let Ok(canonical_spawn_metadata) = canonical_spawn_metadata.lock() else {
            warn!(
                map_id,
                instance_id,
                difficulty_id,
                "CanonicalSpawnMetadataLikeCpp mutex poisoned; skipping InitSpawnGroupState hook"
            );
            return;
        };

        let pool_init_report = managed_map.map_mut().init_pools_for_map_like_cpp(
            canonical_spawn_metadata.pool_mgr_like_cpp(),
            wow_map::pool_explicit_roll_like_cpp,
            wow_map::pool_choose_equal_indices_like_cpp,
        );
        if pool_init_report.attempted() > 0 || pool_init_report.error_count() > 0 {
            debug!(
                map_id,
                instance_id,
                difficulty_id,
                attempted = pool_init_report.attempted(),
                planned = pool_init_report.planned(),
                errors = pool_init_report.error_count(),
                spawn_one_actions = pool_init_report.spawn_one_actions(),
                respawn_one_actions = pool_init_report.respawn_one_actions(),
                despawn_one_actions = pool_init_report.despawn_one_actions(),
                "Applied represented C++ PoolMgr::InitPoolsForMap autospawn plans to map-owned pool data before LoadRespawnTimes; live entity side effects remain report-only"
            );
        }
        for error in &pool_init_report.errors {
            warn!(
                map_id,
                instance_id,
                difficulty_id,
                pool_id = error.pool_id,
                error = ?error.error,
                "PoolMgr::InitPoolsForMap represented autospawn planning failed for pool; leaving entity side effects unexecuted"
            );
        }

        let respawn_report = apply_persisted_respawns_to_managed_map_like_cpp(
            managed_map,
            persisted_respawn_times.as_ref(),
            map_store.as_ref(),
        );
        if respawn_report.candidates > 0 {
            debug!(
                map_id,
                instance_id,
                difficulty_id,
                candidates = respawn_report.candidates,
                inserted = respawn_report.inserted,
                replaced_existing = respawn_report.replaced_existing,
                rejected_zero_spawn_id = respawn_report.rejected_zero_spawn_id,
                rejected_unsupported_type = respawn_report.rejected_unsupported_type,
                rejected_existing_sooner_or_equal = respawn_report.rejected_existing_sooner_or_equal,
                skipped_non_world_map = respawn_report.skipped_non_world_map,
                skipped_instanceable_map = respawn_report.skipped_instanceable_map,
                "Applied C++ startup LoadRespawnTimes snapshot to canonical map before InitSpawnGroupState"
            );
        }

        let groups = canonical_spawn_metadata.spawn_group_templates_for_map_like_cpp(map_id);
        if groups.is_empty() {
            debug!(
                map_id,
                instance_id,
                difficulty_id,
                "InitSpawnGroupState hook found no spawn groups for map"
            );
            return;
        }

        let group_templates = groups
            .iter()
            .map(|(_group_id, template)| *template)
            .collect::<Vec<_>>();
        let map_ref = ConditionMapRef::new(map_id, instance_id);
        let map_state = ConditionMapStateSnapshot {
            active_event_ids: &[],
            world_states: &[],
            difficulty_id,
            instance_data: &[],
            instance_data64: &[],
            boss_states: &[],
            scenario_step_id: None,
        };
        let changes =
            managed_map
                .map_mut()
                .init_spawn_group_state_like_cpp(group_templates, |group| {
                    is_spawn_group_meeting_map_conditions_like_cpp(
                        condition_store.as_ref(),
                        group.group_id,
                        map_ref,
                        Some(map_state),
                        &[],
                    )
                });
        let toggled = changes
            .iter()
            .filter(|(_group_id, change)| {
                matches!(change, wow_map::SpawnGroupActiveChange::Toggled)
            })
            .count();
        debug!(
            map_id,
            instance_id,
            difficulty_id,
            groups_evaluated = changes.len(),
            toggled,
            "Applied C++ InitSpawnGroupState hook to canonical map"
        );
    });
}
