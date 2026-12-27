use super::super::*;
use wow_persistence::GameEventPersistencePortLikeCpp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalGameEventSchedulerLikeCpp {
    next_check: Instant,
    config_event_announce: bool,
}

impl CanonicalGameEventSchedulerLikeCpp {
    pub(crate) fn start_system(now: Instant, next_delay_ms: u64) -> Self {
        Self {
            next_check: now
                + Duration::from_millis(u64::from(
                    clamp_game_event_delay_ms_like_cpp(next_delay_ms).max(1),
                )),
            config_event_announce: false,
        }
    }
    pub(crate) fn with_event_announce_like_cpp(mut self, enabled: bool) -> Self {
        self.config_event_announce = enabled;
        self
    }
    pub(crate) fn config_event_announce_like_cpp(&self) -> bool {
        self.config_event_announce
    }
    pub(crate) fn is_due(&self, now: Instant) -> bool {
        now >= self.next_check
    }
    pub(crate) fn due_lag(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.next_check)
    }
    pub(crate) fn set_interval_and_reset(&mut self, now: Instant, next_delay_ms: u64) {
        self.next_check = now
            + Duration::from_millis(u64::from(
                clamp_game_event_delay_ms_like_cpp(next_delay_ms).max(1),
            ));
    }
}

pub(crate) fn clamp_game_event_delay_ms_like_cpp(delay_ms: u64) -> u32 {
    u32::try_from(delay_ms).unwrap_or(u32::MAX)
}

pub(crate) fn current_unix_time_secs_like_cpp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

pub(crate) fn game_event_quest_complete_response_from_summary_like_cpp(
    quest_id: u32,
    summary: &GameEventQuestCompleteDbBridgeSummaryLikeCpp,
) -> GameEventQuestCompleteResponseLikeCpp {
    GameEventQuestCompleteResponseLikeCpp {
        quest_id,
        condition_save_updates_queued: summary.condition_save_updates_queued,
        condition_save_updates_executed: summary.condition_save_updates_executed,
        condition_save_updates_failed: summary.condition_save_updates_failed,
        condition_save_updates_skipped_non_progress: summary
            .condition_save_updates_skipped_non_progress,
        save_world_event_state_requested: summary.save_world_event_state_requested,
        world_event_state_save_requested: summary.world_event_state_save_requested,
        world_event_state_saves_queued: summary.world_event_state_summary.saves_queued,
        world_event_state_saves_executed: summary.world_event_state_summary.saves_executed,
        world_event_state_saves_failed: summary.world_event_state_summary.saves_failed,
        world_event_state_saves_skipped_event_id_out_of_range: summary
            .world_event_state_summary
            .saves_skipped_event_id_out_of_range,
        world_event_state_saves_skipped_missing_event: summary
            .world_event_state_summary
            .saves_skipped_missing_event,
        force_game_event_update_requested: summary.force_game_event_update_requested_flag,
        force_game_event_update_requests: summary.force_game_event_update_requested,
        processor_failed: false,
    }
}

pub(crate) fn game_event_quest_complete_processor_failed_response_like_cpp(
    quest_id: u32,
) -> GameEventQuestCompleteResponseLikeCpp {
    GameEventQuestCompleteResponseLikeCpp {
        quest_id,
        processor_failed: true,
        ..GameEventQuestCompleteResponseLikeCpp::default()
    }
}

pub(crate) async fn run_game_event_quest_complete_processor_like_cpp(
    command_rx: flume::Receiver<GameEventQuestCompleteCommandLikeCpp>,
    canonical_spawn_metadata: SharedCanonicalSpawnMetadataLikeCpp,
    game_event_persistence: Arc<dyn GameEventPersistencePortLikeCpp>,
) {
    while let Ok(command) = command_rx.recv_async().await {
        let quest_id = command.quest_id;
        let (mut summary, ws_updates) = {
            let Ok(mut metadata) = canonical_spawn_metadata.lock() else {
                tracing::error!(
                    quest_id,
                    "CanonicalSpawnMetadataLikeCpp mutex poisoned during HandleQuestComplete"
                );
                let _ = command.response_tx.try_send(
                    game_event_quest_complete_processor_failed_response_like_cpp(quest_id),
                );
                continue;
            };
            let outcome = metadata.represented_handle_game_event_quest_complete_like_cpp(
                quest_id,
                current_unix_time_secs_like_cpp(),
            );
            let ws = match outcome {
                wow_game_events::GameEventQuestCompleteOutcomeLikeCpp::Progress(
                    wow_game_events::GameEventConditionProgressOutcomeLikeCpp::Progressed(p),
                ) => metadata.game_event_world_state_updates_like_cpp(p.event_id),
                _ => Vec::new(),
            };
            (
                materialize_game_event_quest_complete_db_bridge_like_cpp(&outcome, &metadata),
                ws,
            )
        };
        execute_game_event_quest_complete_condition_save_db_bridge_like_cpp(
            game_event_persistence.as_ref(),
            &mut summary,
        )
        .await;
        execute_game_event_world_event_state_db_bridge_like_cpp(
            game_event_persistence.as_ref(),
            &mut summary.world_event_state_summary,
        )
        .await;
        if !ws_updates.is_empty() {
            wow_world_core::game_event_runtime_bridge::fanout_global_game_event_world_state_updates_like_cpp(&ws_updates);
        }
        if summary.force_game_event_update_requested_flag {
            wow_world_core::game_event_runtime_bridge::request_force_game_event_update_like_cpp();
        }
        let _ =
            command
                .response_tx
                .try_send(game_event_quest_complete_response_from_summary_like_cpp(
                    quest_id, &summary,
                ));
    }
}

#[allow(dead_code)]
pub(crate) fn represented_game_event_world_conditions_met_like_cpp(_event_id: u16) -> bool {
    false
}

static PENDING_MANUAL_GAME_EVENT_OUTCOMES: std::sync::OnceLock<
    Mutex<Vec<spawn_store_loader::GameEventUpdateOutcomeLikeCpp>>,
> = std::sync::OnceLock::new();

pub(crate) fn enqueue_manual_game_event_outcome_like_cpp(
    outcome: spawn_store_loader::GameEventUpdateOutcomeLikeCpp,
) {
    if let Ok(mut q) = PENDING_MANUAL_GAME_EVENT_OUTCOMES
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
    {
        q.push(outcome);
    }
    wow_world_core::game_event_runtime_bridge::request_force_game_event_update_like_cpp();
}

pub(crate) fn drain_manual_game_event_outcomes_like_cpp()
-> Vec<spawn_store_loader::GameEventUpdateOutcomeLikeCpp> {
    PENDING_MANUAL_GAME_EVENT_OUTCOMES
        .get()
        .and_then(|c| c.lock().ok().map(|mut q| std::mem::take(&mut *q)))
        .unwrap_or_default()
}

pub(crate) fn has_pending_manual_game_event_outcomes_like_cpp() -> bool {
    PENDING_MANUAL_GAME_EVENT_OUTCOMES
        .get()
        .and_then(|c| c.lock().ok().map(|q| !q.is_empty()))
        .unwrap_or(false)
}

pub(crate) struct CanonicalGameEventControlAdapterLikeCpp(
    pub(crate) SharedCanonicalSpawnMetadataLikeCpp,
);

impl wow_world_core::game_event_runtime_bridge::GameEventRuntimeControlPortLikeCpp
    for CanonicalGameEventControlAdapterLikeCpp
{
    fn active_events_like_cpp(&self) -> Vec<(u16, String)> {
        self.0
            .lock()
            .map(|m| m.active_game_event_descriptions_like_cpp())
            .unwrap_or_default()
    }
    fn event_info_like_cpp(
        &self,
        event_id: u16,
        now_unix: u64,
    ) -> Option<wow_world_core::game_event_runtime_bridge::GameEventInfoSnapshotLikeCpp> {
        let m = self.0.lock().ok()?;
        let ev = m.game_event_like_cpp(event_id)?;
        let next_check_secs = match m.next_check_game_event_like_cpp(event_id, now_unix) {
            wow_game_events::GameEventNextCheckOutcomeLikeCpp::DelaySecs(d) => Some(d),
            _ => None,
        };
        Some(
            wow_world_core::game_event_runtime_bridge::GameEventInfoSnapshotLikeCpp {
                event_id,
                description: ev.description.clone(),
                is_active: m
                    .game_event_active_set_like_cpp()
                    .is_active_event_like_cpp(event_id),
                start_unix: ev.start,
                end_unix: ev.end,
                occurence_minutes: u64::from(ev.occurence),
                length_minutes: u64::from(ev.length),
                next_check_secs,
                holiday_id: ev.holiday_id,
                announce: ev.announce,
            },
        )
    }
    fn start_event_like_cpp(
        &self,
        event_id: u16,
        now_unix: u64,
    ) -> wow_world_core::game_event_runtime_bridge::GameEventControlResultLikeCpp {
        use wow_world_core::game_event_runtime_bridge::GameEventControlResultLikeCpp as Res;
        let Ok(mut m) = self.0.lock() else {
            return Res::Unavailable;
        };
        match m.manual_start_game_event_outcome_like_cpp(event_id, now_unix) {
            Ok((description, outcome)) => {
                enqueue_manual_game_event_outcome_like_cpp(outcome);
                Res::Started {
                    event_id,
                    description,
                }
            }
            Err(true) => Res::AlreadyActive { event_id },
            Err(false) => Res::NotFound { event_id },
        }
    }
    fn stop_event_like_cpp(
        &self,
        event_id: u16,
        now_unix: u64,
    ) -> wow_world_core::game_event_runtime_bridge::GameEventControlResultLikeCpp {
        use wow_world_core::game_event_runtime_bridge::GameEventControlResultLikeCpp as Res;
        let Ok(mut m) = self.0.lock() else {
            return Res::Unavailable;
        };
        match m.manual_stop_game_event_outcome_like_cpp(event_id, now_unix) {
            Ok((description, outcome)) => {
                enqueue_manual_game_event_outcome_like_cpp(outcome);
                Res::Stopped {
                    event_id,
                    description,
                }
            }
            Err(true) => Res::NotActive { event_id },
            Err(false) => Res::NotFound { event_id },
        }
    }
    fn active_world_state_updates_like_cpp(&self) -> Vec<(i32, i32)> {
        self.0
            .lock()
            .map(|m| m.active_game_event_world_states_like_cpp())
            .unwrap_or_default()
    }
    fn world_state_updates_for_event_like_cpp(&self, event_id: u16) -> Vec<(i32, i32)> {
        self.0
            .lock()
            .map(|m| m.game_event_world_state_updates_like_cpp(event_id))
            .unwrap_or_default()
    }
    fn active_npc_vendor_items_like_cpp(
        &self,
        creature_entry: u32,
    ) -> Vec<wow_world_core::game_event_runtime_bridge::GameEventActiveVendorItemLikeCpp> {
        self.0.lock().map(|m| m.game_event_active_npc_vendor_items_like_cpp(creature_entry).iter().map(|r| wow_world_core::game_event_runtime_bridge::GameEventActiveVendorItemLikeCpp { item: r.item, maxcount: r.maxcount, incrtime: r.incrtime, extended_cost: r.extended_cost, vendor_type: r.vendor_type, player_condition_id: r.player_condition_id, ignore_filtering: r.ignore_filtering }).collect()).unwrap_or_default()
    }
    fn active_quest_ids_for_giver_like_cpp(
        &self,
        is_gameobject: bool,
        giver_entry: u32,
    ) -> Vec<u32> {
        self.0
            .lock()
            .map(|m| m.active_game_event_quest_ids_for_giver_like_cpp(is_gameobject, giver_entry))
            .unwrap_or_default()
    }
}
