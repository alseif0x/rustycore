// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Regression tests proving periodic `WUPDATE_EVENTS` game-event DB writes
//! execute asynchronously off the world update tick without tripping
//! `WARN sql.performances: Sync-style DB query executed inside a world update tick`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use wow_database::{
    warn_about_sync_queries_enabled_like_cpp, warn_about_sync_queries_scope_like_cpp,
};
use wow_persistence::{
    GameEventConditionSaveLoadOutcomeLikeCpp, GameEventPersistenceMutationLikeCpp,
    GameEventPersistenceMutationOutcomeLikeCpp, GameEventPersistencePortLikeCpp,
    PersistenceFutureLikeCpp,
};
use wow_world_core::game_event_db_writer::{
    drain_game_event_db_writer_like_cpp, spawn_game_event_db_writer_like_cpp,
};

#[derive(Default)]
struct RecordingSyncWarnGameEventPersistencePort {
    recorded: Mutex<Vec<(GameEventPersistenceMutationLikeCpp, bool)>>,
    entered: Option<Arc<Notify>>,
    gate: Option<Arc<Notify>>,
}

impl GameEventPersistencePortLikeCpp for RecordingSyncWarnGameEventPersistencePort {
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
            let sync_warn_enabled = warn_about_sync_queries_enabled_like_cpp();
            if let Some(entered) = &self.entered {
                entered.notify_one();
            }
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            self.recorded
                .lock()
                .unwrap()
                .push((mutation, sync_warn_enabled));
            GameEventPersistenceMutationOutcomeLikeCpp::Applied
        })
    }
}

#[tokio::test]
async fn periodic_wupdate_events_mutations_run_off_tick_without_sync_query_warning_like_cpp() {
    let entered = Arc::new(Notify::new());
    let gate = Arc::new(Notify::new());
    let port = Arc::new(RecordingSyncWarnGameEventPersistencePort {
        recorded: Mutex::new(Vec::new()),
        entered: Some(Arc::clone(&entered)),
        gate: Some(Arc::clone(&gate)),
    });
    let (writer_tx, writer_handle) = spawn_game_event_db_writer_like_cpp(port.clone());

    let state_save = GameEventPersistenceMutationLikeCpp::SaveWorldEventState {
        event_id: 2,
        state: 4,
        next_start: 20,
    };
    let state_delete = GameEventPersistenceMutationLikeCpp::DeleteWorldEventState {
        event_id: 3,
        delete_condition_saves: true,
        delete_world_event_state: true,
    };
    // Simulate the hourly `:00:01` burst of 5 simultaneous game-event starts
    // that each queue `CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_SEASONAL_BY_EVENT`.
    let hourly_seasonal_resets: Vec<_> = (1..=5_u16)
        .map(
            |event_id| GameEventPersistenceMutationLikeCpp::ResetSeasonalQuests {
                event_id,
                event_start_time: 1_767_333_600 + i64::from(event_id),
            },
        )
        .collect();

    // Submit from inside the world-tick sync-query warning scope. Submission
    // must return immediately without blocking even though the DB port is gated.
    let caller_saw_sync_warn_scope = warn_about_sync_queries_scope_like_cpp(async {
        let enabled = warn_about_sync_queries_enabled_like_cpp();
        writer_tx
            .submit_mutations_like_cpp(vec![state_save.clone(), state_delete.clone()])
            .expect("state batch should enqueue");
        writer_tx
            .submit_mutations_like_cpp(hourly_seasonal_resets.clone())
            .expect("seasonal reset burst should enqueue");
        enabled
    })
    .await;
    assert!(caller_saw_sync_warn_scope);

    let total_mutations = 2 + hourly_seasonal_resets.len();
    for _ in 0..total_mutations {
        tokio::time::timeout(Duration::from_secs(2), entered.notified())
            .await
            .expect("background writer should execute queued mutation");
        gate.notify_one();
    }
    drop(writer_tx);
    drain_game_event_db_writer_like_cpp(writer_handle).await;

    let mut expected = vec![(state_save, false), (state_delete, false)];
    expected.extend(hourly_seasonal_resets.into_iter().map(|m| (m, false)));
    assert_eq!(
        *port.recorded.lock().unwrap(),
        expected,
        "every WUPDATE_EVENTS DB mutation must persist in FIFO order outside WARN_SYNC_QUERIES_LIKE_CPP"
    );
}

#[test]
fn canonical_map_update_loop_does_not_await_game_event_db_writes_inside_sync_warn_scope() {
    let source = include_str!("../src/runtime/map/update_loop.rs");
    assert!(
        source.contains("spawn_game_event_db_writer_like_cpp("),
        "spawn_canonical_map_update_loop must spawn the async FIFO game-event DB writer"
    );
    assert!(
        source.contains("drain_game_event_db_writer_like_cpp("),
        "spawn_canonical_map_update_loop must drain the async game-event DB writer on shutdown"
    );
    assert!(
        !source.contains("execute_game_event_world_event_state_db_bridge_like_cpp(\n"),
        "WUPDATE_EVENTS must not await world-event state DB writes directly on the world tick"
    );
    assert!(
        !source.contains("execute_game_event_seasonal_quest_db_deletes_like_cpp(\n"),
        "WUPDATE_EVENTS must not await seasonal-quest DB deletes directly on the world tick"
    );
}
