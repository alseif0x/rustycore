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
