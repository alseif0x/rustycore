// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Async FIFO persistence writer for periodic `WUPDATE_EVENTS` DB writes.
//!
//! C++ anchors:
//! - `GameEventMgr::SaveWorldEventStateToDB` (`GameEventMgr.cpp:1590-1604`)
//!   queues `CHAR_DEL_GAME_EVENT_SAVE` + `CHAR_INS_GAME_EVENT_SAVE` via
//!   `CharacterDatabase.CommitTransaction(trans)` (async worker pool).
//! - `GameEventMgr::StopEvent` (`GameEventMgr.cpp:201-210`) queues condition-
//!   and state-save deletes via `CharacterDatabase.CommitTransaction(trans)`.
//! - `World::ResetEventSeasonalQuests` (`World.cpp:3747-3759`) queues
//!   `CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_SEASONAL_BY_EVENT` via
//!   `CharacterDatabase.Execute(stmt)` (async worker pool) before resetting
//!   online players' seasonal quest state.
//! - `DatabaseWorkerPool<T>::CommitTransaction` & `Execute`
//!   (`DatabaseWorkerPool.cpp:302-326, 533-540`) post to the async worker
//!   queue instead of acquiring a sync connection (`GetFreeConnection`,
//!   `DatabaseWorkerPool.cpp:476-485`), so `WorldUpdateLoop()` neither stalls
//!   on MySQL I/O nor triggers `sql.performances` sync-query warnings.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use wow_persistence::{
    GameEventPersistenceMutationLikeCpp, GameEventPersistenceMutationOutcomeLikeCpp,
    GameEventPersistencePortLikeCpp,
};

const GAME_EVENT_DB_WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Non-blocking FIFO handle to the background `WUPDATE_EVENTS` persistence task.
#[derive(Debug, Clone)]
pub struct GameEventDbWriterSenderLikeCpp {
    tx: mpsc::UnboundedSender<Vec<GameEventPersistenceMutationLikeCpp>>,
}

impl GameEventDbWriterSenderLikeCpp {
    /// Enqueue a batch of game-event DB mutations to run asynchronously off the
    /// world update tick in strict FIFO order.
    ///
    /// Returns `Ok(())` when queued (or empty), or `Err(dropped)` if the
    /// background writer task has already stopped.
    pub fn submit_mutations_like_cpp(
        &self,
        mutations: Vec<GameEventPersistenceMutationLikeCpp>,
    ) -> Result<(), Vec<GameEventPersistenceMutationLikeCpp>> {
        if mutations.is_empty() {
            return Ok(());
        }
        self.tx.send(mutations).map_err(|err| err.0)
    }
}

/// Spawn the dedicated FIFO background writer for `WUPDATE_EVENTS` DB writes.
///
/// Running in its own `tokio::spawn` task keeps MySQL I/O off the world update
/// tick and outside `WARN_SYNC_QUERIES_LIKE_CPP`, matching C++
/// `CharacterDatabase.CommitTransaction` / `CharacterDatabase.Execute`.
pub fn spawn_game_event_db_writer_like_cpp(
    persistence: Arc<dyn GameEventPersistencePortLikeCpp>,
) -> (GameEventDbWriterSenderLikeCpp, tokio::task::JoinHandle<()>) {
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<GameEventPersistenceMutationLikeCpp>>();
    let handle = tokio::spawn(async move {
        while let Some(batch) = rx.recv().await {
            let batch_len = batch.len();
            for (index, mutation) in batch.into_iter().enumerate() {
                let (mutation_kind, event_id) = match &mutation {
                    GameEventPersistenceMutationLikeCpp::ReplaceConditionSave {
                        event_id, ..
                    } => ("ReplaceConditionSave", u16::from(*event_id)),
                    GameEventPersistenceMutationLikeCpp::SaveWorldEventState {
                        event_id, ..
                    } => ("SaveWorldEventState", u16::from(*event_id)),
                    GameEventPersistenceMutationLikeCpp::DeleteWorldEventState {
                        event_id, ..
                    } => ("DeleteWorldEventState", u16::from(*event_id)),
                    GameEventPersistenceMutationLikeCpp::ResetSeasonalQuests {
                        event_id, ..
                    } => ("ResetSeasonalQuests", *event_id),
                };
                if let GameEventPersistenceMutationOutcomeLikeCpp::Failed { reason } =
                    persistence.execute_mutation_like_cpp(mutation).await
                {
                    tracing::error!(
                        error = %reason,
                        mutation_index = index + 1,
                        batch_len,
                        mutation_kind,
                        event_id,
                        "Failed to execute async C++ WUPDATE_EVENTS game-event DB mutation; continuing background writer"
                    );
                }
            }
        }
    });
    (GameEventDbWriterSenderLikeCpp { tx }, handle)
}

/// Wait up to a bounded deadline for the closed game-event DB writer to drain.
pub async fn drain_game_event_db_writer_like_cpp(mut handle: tokio::task::JoinHandle<()>) {
    match tokio::time::timeout(GAME_EVENT_DB_WRITER_DRAIN_TIMEOUT, &mut handle).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            tracing::error!(%error, "Async game-event DB writer failed while draining");
        }
        Err(_) => {
            handle.abort();
            tracing::error!(
                timeout_ms = GAME_EVENT_DB_WRITER_DRAIN_TIMEOUT.as_millis(),
                "Async game-event DB writer timed out while draining; aborting background task"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::sync::Notify;
    use wow_persistence::{GameEventConditionSaveLoadOutcomeLikeCpp, PersistenceFutureLikeCpp};

    tokio::task_local! {
        static TEST_WORLD_TICK_SCOPE: bool;
    }

    #[derive(Default)]
    struct MockGameEventPersistencePort {
        recorded: Mutex<Vec<(GameEventPersistenceMutationLikeCpp, bool)>>,
        entered: Option<Arc<Notify>>,
        gate: Option<Arc<Notify>>,
    }

    impl GameEventPersistencePortLikeCpp for MockGameEventPersistencePort {
        fn load_condition_saves_like_cpp<'a>(
            &'a self,
        ) -> PersistenceFutureLikeCpp<'a, GameEventConditionSaveLoadOutcomeLikeCpp> {
            Box::pin(async { GameEventConditionSaveLoadOutcomeLikeCpp::Loaded(Vec::new()) })
        }

        fn execute_mutation_like_cpp<'a>(
            &'a self,
            mutation: GameEventPersistenceMutationLikeCpp,
        ) -> PersistenceFutureLikeCpp<'a, GameEventPersistenceMutationOutcomeLikeCpp> {
            Box::pin(async move {
                let inherited_tick_scope = TEST_WORLD_TICK_SCOPE.try_with(|v| *v).unwrap_or(false);
                if let Some(entered) = &self.entered {
                    entered.notify_one();
                }
                if let Some(gate) = &self.gate {
                    gate.notified().await;
                }
                self.recorded
                    .lock()
                    .unwrap()
                    .push((mutation, inherited_tick_scope));
                GameEventPersistenceMutationOutcomeLikeCpp::Applied
            })
        }
    }

    #[tokio::test]
    async fn writer_preserves_fifo_order_without_blocking_or_inheriting_tick_scope() {
        let entered = Arc::new(Notify::new());
        let gate = Arc::new(Notify::new());
        let port = Arc::new(MockGameEventPersistencePort {
            recorded: Mutex::new(Vec::new()),
            entered: Some(Arc::clone(&entered)),
            gate: Some(Arc::clone(&gate)),
        });
        let (tx, handle) = spawn_game_event_db_writer_like_cpp(port.clone());

        let m1 = GameEventPersistenceMutationLikeCpp::SaveWorldEventState {
            event_id: 2,
            state: 4,
            next_start: 20,
        };
        let m2 = GameEventPersistenceMutationLikeCpp::DeleteWorldEventState {
            event_id: 3,
            delete_condition_saves: true,
            delete_world_event_state: true,
        };
        let m3 = GameEventPersistenceMutationLikeCpp::ResetSeasonalQuests {
            event_id: 9,
            event_start_time: 1234,
        };

        let caller_in_scope = TEST_WORLD_TICK_SCOPE
            .scope(true, async {
                tx.submit_mutations_like_cpp(vec![m1.clone(), m2.clone()])
                    .unwrap();
                tx.submit_mutations_like_cpp(vec![m3.clone()]).unwrap();
                TEST_WORLD_TICK_SCOPE.try_with(|v| *v).unwrap_or(false)
            })
            .await;
        assert!(caller_in_scope);

        for _ in 0..3 {
            tokio::time::timeout(Duration::from_secs(2), entered.notified())
                .await
                .expect("writer should start next queued mutation");
            gate.notify_one();
        }
        drop(tx);
        drain_game_event_db_writer_like_cpp(handle).await;

        assert_eq!(
            *port.recorded.lock().unwrap(),
            vec![(m1, false), (m2, false), (m3, false)]
        );
    }

    #[tokio::test]
    async fn writer_returns_dropped_mutations_when_worker_stopped() {
        let port = Arc::new(MockGameEventPersistencePort::default());
        let (tx, handle) = spawn_game_event_db_writer_like_cpp(port);
        handle.abort();
        let _ = handle.await;

        let mutation = GameEventPersistenceMutationLikeCpp::ResetSeasonalQuests {
            event_id: 7,
            event_start_time: 999,
        };
        let err = tx
            .submit_mutations_like_cpp(vec![mutation.clone()])
            .expect_err("closed writer must return dropped mutations");
        assert_eq!(err, vec![mutation]);
    }
}
