// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for C++ `Player::LoadFromDB` / `Player::Update` / `Player::SaveToDB`
//! periodic-save timer scheduling (`Player.cpp:1056-1066, 17628-17630, 19326`).

use crate::{DEFAULT_PLAYER_SAVE_INTERVAL_MS_LIKE_CPP, SessionLifecycleState};

#[test]
fn first_save_bounds_match_cpp_load_from_db_formula() {
    assert_eq!(
        SessionLifecycleState::first_player_save_delay_bounds_like_cpp(
            DEFAULT_PLAYER_SAVE_INTERVAL_MS_LIKE_CPP
        ),
        (450_000, 1_350_000)
    );
    assert_eq!(
        SessionLifecycleState::first_player_save_delay_bounds_like_cpp(100),
        (50, 150)
    );
    assert_eq!(
        SessionLifecycleState::first_player_save_delay_bounds_like_cpp(0),
        (0, 0)
    );
    assert_eq!(
        SessionLifecycleState::first_player_save_delay_bounds_like_cpp(1),
        (1, 1)
    );
    assert_eq!(
        SessionLifecycleState::first_player_save_delay_bounds_like_cpp(u32::MAX),
        (u32::MAX / 2, u32::MAX)
    );
}

#[test]
fn randomize_first_save_clears_stale_pending_flag_and_clamps_picker() {
    let mut state = SessionLifecycleState::new_like_cpp();
    state.set_player_save_interval_ms_like_cpp(100);
    state.update_player_save_timer_like_cpp(100);
    assert!(state.pending_periodic_player_save_like_cpp());
    assert_eq!(state.next_player_save_ms_like_cpp(), 0);

    state.randomize_first_player_save_timer_with_like_cpp(|min, max| {
        assert_eq!((min, max), (50, 150));
        // Out-of-range value must clamp safely into [min, max].
        999
    });
    assert!(!state.pending_periodic_player_save_like_cpp());
    assert_eq!(state.next_player_save_ms_like_cpp(), 150);

    // Reaching 150 ms arms pending; resetting after save restores exact CONFIG_INTERVAL_SAVE (100).
    state.update_player_save_timer_like_cpp(149);
    assert!(!state.pending_periodic_player_save_like_cpp());
    assert_eq!(state.next_player_save_ms_like_cpp(), 1);
    state.update_player_save_timer_like_cpp(1);
    assert!(state.pending_periodic_player_save_like_cpp());
    assert_eq!(state.next_player_save_ms_like_cpp(), 0);

    state.reset_player_save_timer_like_cpp();
    assert!(!state.pending_periodic_player_save_like_cpp());
    assert_eq!(state.next_player_save_ms_like_cpp(), 100);
}

#[test]
fn randomize_first_save_keeps_zero_interval_disabled_and_clears_pending() {
    let mut state = SessionLifecycleState::new_like_cpp();
    state.set_player_save_interval_ms_like_cpp(10);
    state.update_player_save_timer_like_cpp(10);
    assert!(state.pending_periodic_player_save_like_cpp());

    // Simulate disabling autosave before next login.
    state.player_save_interval_ms_like_cpp = 0;
    let mut picker_called = false;
    state.randomize_first_player_save_timer_with_like_cpp(|_, _| {
        picker_called = true;
        42
    });
    assert!(!picker_called);
    assert!(!state.pending_periodic_player_save_like_cpp());
    assert_eq!(state.next_player_save_ms_like_cpp(), 0);

    state.update_player_save_timer_like_cpp(100_000);
    assert!(!state.pending_periodic_player_save_like_cpp());
}

#[test]
fn randomize_first_save_spreads_logins_across_cpp_window() {
    let mut state = SessionLifecycleState::new_like_cpp();
    state.set_player_save_interval_ms_like_cpp(DEFAULT_PLAYER_SAVE_INTERVAL_MS_LIKE_CPP);

    let mut samples = std::collections::BTreeSet::new();
    for _ in 0..64 {
        state.randomize_first_player_save_timer_like_cpp();
        let delay = state.next_player_save_ms_like_cpp();
        assert!(
            (450_000..=1_350_000).contains(&delay),
            "first save delay {delay} outside [450_000, 1_350_000]"
        );
        assert!(!state.pending_periodic_player_save_like_cpp());
        samples.insert(delay);
    }
    assert!(
        samples.len() > 1,
        "randomized first save delays should stagger concurrent logins"
    );
}

#[test]
fn periodic_save_under_concurrent_load_staggers_burst_and_preserves_cadence() {
    const SESSION_COUNT: usize = 64;
    const INTERVAL_MS: u32 = 60_000;
    const TICK_MS: u32 = 50;
    const TOTAL_TICKS: u32 = (INTERVAL_MS * 3 + INTERVAL_MS / 2) / TICK_MS;

    let mut sessions = (0..SESSION_COUNT)
        .map(|_| {
            let mut state = SessionLifecycleState::new_like_cpp();
            state.set_player_save_interval_ms_like_cpp(INTERVAL_MS);
            state.randomize_first_player_save_timer_like_cpp();
            state
        })
        .collect::<Vec<_>>();

    let mut save_counts = vec![0usize; SESSION_COUNT];
    let mut first_save_tick = vec![None::<u32>; SESSION_COUNT];
    let mut max_saves_in_single_tick = 0usize;

    for tick in 1..=TOTAL_TICKS {
        let mut saves_this_tick = 0usize;
        for (idx, state) in sessions.iter_mut().enumerate() {
            state.update_player_save_timer_like_cpp(TICK_MS);
            if state.pending_periodic_player_save_like_cpp() {
                saves_this_tick += 1;
                save_counts[idx] += 1;
                first_save_tick[idx].get_or_insert(tick);
                state.reset_player_save_timer_like_cpp();
                assert!(
                    !state.pending_periodic_player_save_like_cpp(),
                    "reset after save must clear pending flag"
                );
                assert_eq!(
                    state.next_player_save_ms_like_cpp(),
                    INTERVAL_MS,
                    "subsequent periodic save must use exact CONFIG_INTERVAL_SAVE"
                );
            }
        }
        max_saves_in_single_tick = max_saves_in_single_tick.max(saves_this_tick);
    }

    assert!(
        max_saves_in_single_tick < SESSION_COUNT / 4,
        "randomized initial window should prevent thundering herd (peak {max_saves_in_single_tick}/{SESSION_COUNT})"
    );
    let distinct_first_ticks: std::collections::BTreeSet<_> =
        first_save_tick.iter().copied().flatten().collect();
    assert!(
        distinct_first_ticks.len() > 16,
        "64 concurrent logins should stagger across many distinct ticks"
    );
    for (idx, count) in save_counts.iter().enumerate() {
        assert!(
            (3..=4).contains(count),
            "session {idx} completed {count} saves over 3.5 intervals (expected 3..=4)"
        );
    }
}

#[tokio::test]
async fn periodic_save_under_async_load_handles_contention_retries_and_transfer_deferral() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::Semaphore;

    const SESSION_COUNT: usize = 32;
    const INTERVAL_MS: u32 = 200;

    let db_pool = Arc::new(Semaphore::new(4));
    let committed_saves = Arc::new(AtomicUsize::new(0));
    let injected_failures = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::with_capacity(SESSION_COUNT);
    for session_id in 0..SESSION_COUNT {
        let pool = Arc::clone(&db_pool);
        let committed = Arc::clone(&committed_saves);
        let failures = Arc::clone(&injected_failures);
        handles.push(tokio::spawn(async move {
            let mut state = SessionLifecycleState::new_like_cpp();
            state.set_player_save_interval_ms_like_cpp(INTERVAL_MS);
            state.randomize_first_player_save_timer_like_cpp();

            let mut local_commits = 0usize;
            let mut transfer_active = session_id % 4 == 0;
            let mut fail_first_attempt = session_id % 5 == 0;

            for tick in 0..16u32 {
                if tick == 4 {
                    transfer_active = false;
                }
                state.update_player_save_timer_like_cpp(50);
                if !state.pending_periodic_player_save_like_cpp() || transfer_active {
                    continue;
                }
                let _permit = pool.acquire().await.expect("pool open");
                tokio::task::yield_now().await;
                if fail_first_attempt {
                    fail_first_attempt = false;
                    failures.fetch_add(1, Ordering::SeqCst);
                    // Failed DB write must leave pending obligation armed for retry.
                    assert!(state.pending_periodic_player_save_like_cpp());
                    continue;
                }
                state.reset_player_save_timer_like_cpp();
                committed.fetch_add(1, Ordering::SeqCst);
                local_commits += 1;
            }
            assert!(
                local_commits >= 2,
                "session {session_id} should commit at least 2 periodic saves despite contention/deferral/retry (got {local_commits})"
            );
        }));
    }

    for handle in handles {
        handle.await.expect("periodic-save worker must not panic");
    }
    assert!(injected_failures.load(Ordering::SeqCst) >= 6);
    assert!(committed_saves.load(Ordering::SeqCst) >= SESSION_COUNT * 2);
}
