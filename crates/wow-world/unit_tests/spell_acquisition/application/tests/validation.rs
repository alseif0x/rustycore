//! Validation packets.
//!
//! Separated from tests.rs under #709.
//! Session-free preparation/validation tests migrated to `wow-world-spell`
//! under `#1441` T1.

use super::*;

#[test]
fn prepared_acquisition_cannot_cross_character_boundaries() {
    let (source, plan) = direct_learn_plan();
    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
            .expect("valid prepared acquisition")
    else {
        panic!("expected durable acquisition")
    };
    assert!(
        player_spell_acquisition_persistence_request_like_cpp(43, &prepared, 100, 80, [7; 16],)
            .is_err()
    );

    let (mut other_session, send_rx) = make_session();
    other_session.attach_player_controller_like_cpp(crate::session::SessionPlayerController::new(
        wow_core::ObjectGuid::create_player(1, 43),
        "OtherAcquisitionPlayer".to_string(),
        wow_core::Position::ZERO,
        0,
        1,
        1,
        80,
        0,
    ));
    assert_eq!(
        apply_prepared_player_spell_acquisition_like_cpp(&mut other_session, &prepared),
        Err(PlayerSpellAcquisitionRuntimeApplyErrorLikeCpp::InvalidPreparedRuntime)
    );
    assert!(
        wow_world_spell::complete_represented_player_spell_rows_like_cpp(&other_session).is_none(),
        "cross-character rejection occurs before installing runtime state"
    );
    assert!(send_rx.is_empty());
}
