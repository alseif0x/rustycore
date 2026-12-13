//! One canonical mutation/read for the Player difficulty preference family.

use super::*;
use crate::handlers::test_support::session_helpers::current_player_save_snapshot;
use crate::handlers::test_support::session_helpers::player_difficulty_prefs_snapshot;
use crate::handlers::test_support::session_helpers::{
    remove_current_player_from_map, with_owned_player_mut,
};

#[test]
fn difficulty_mutation_runs_once_on_active_and_detached_owner_before_save_projection() {
    let (mut session, _, send_rx) = make_session();
    install_canonical_player_owner_for_test(&mut session, 571, 0);
    let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
    for detached in [false, true] {
        if detached {
            assert!(remove_current_player_from_map(&mut session));
        }
        assert!(replace_difficulty_prefs(&mut session, 2, 15, 4));
        let calls = std::cell::Cell::new(0);
        assert_eq!(
            with_owned_player_mut(&session, |player| {
                calls.set(calls.get() + 1);
                assert!(matches!(
                    manager.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                ));
                let before = player.difficulty_preferences_like_cpp();
                player.set_raid_difficulty_id_like_cpp(14);
                before
            }),
            Some((2, 15, 4))
        );
        assert_eq!(calls.get(), 1);
        assert!(manager.try_lock().is_ok());
        assert_eq!(player_difficulty_prefs_snapshot(&session), Some((2, 14, 4)));
        let snapshot = current_player_save_snapshot(&session).unwrap();
        let request =
            ssf::current_player_character_save_request_like_cpp(&mut session, &snapshot, 123)
                .unwrap();
        assert_eq!(
            (
                request.character.dungeon_difficulty,
                request.character.raid_difficulty,
                request.character.legacy_raid_difficulty
            ),
            (2, 14, 4)
        );
        assert!(
            send_rx.is_empty(),
            "the mutation itself does not publish difficulty packets"
        );
    }
}

#[test]
fn difficulty_mutation_does_not_run_for_stale_or_missing_owner() {
    let (mut session, _, _) = make_session();
    let guid = install_canonical_player_owner_for_test(&mut session, 571, 0);
    let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
    assert!(remove_current_player_from_map(&mut session));
    let mut replacement = Box::new(Player::new(Some(1), false));
    replacement.unit_mut().world_mut().object_mut().create(guid);
    replacement.replace_difficulty_preferences_like_cpp(9, 8, 7);
    let handle = manager
        .lock()
        .unwrap()
        .install_detached_player_like_cpp(replacement)
        .unwrap();
    assert_eq!(
        with_owned_player_mut(&session, |_| panic!("stale owner")),
        None::<()>
    );
    session.core.canonical_map_manager = None;
    assert_eq!(
        with_owned_player_mut(&session, |_| panic!("missing owner")),
        None::<()>
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, Player::difficulty_preferences_like_cpp),
        Some((9, 8, 7))
    );
}
