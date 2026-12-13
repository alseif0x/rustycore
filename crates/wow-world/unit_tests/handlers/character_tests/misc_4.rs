//! Misc scenarios for [`super`].
//!
//! Split out of character_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;

#[tokio::test]
async fn character_enumeration_uses_typed_rows_and_keeps_cleanup_best_effort_like_cpp() {
    let port = CharacterEnumerationPortFixtureLikeCpp::new([
        CharacterEnumerationLoadOutcomeLikeCpp::Loaded {
            rows: vec![character_enumeration_row_like_cpp()],
            expired_ban_cleanup_error: Some("best-effort cleanup failed".to_owned()),
        },
    ]);
    let (mut session, send_rx) = make_session_with_send_capacity(2);
    set_declined_names_used(&mut session, true);
    session.set_character_enumeration_persistence_port_like_cpp(port.clone());

    enum_characters(&mut session).await;

    assert_eq!(
        port.requests(),
        vec![CharacterEnumerationRequestLikeCpp {
            account_id: 1,
            declined_names_used: true,
        }]
    );
    assert!(session_is_legit_character(
        &session,
        &ObjectGuid::create_player(1, 42)
    ));
    assert!(send_rx.try_recv().is_ok());
}
#[tokio::test]
async fn character_enumeration_query_failure_publishes_failure_and_no_legit_guid() {
    let port = CharacterEnumerationPortFixtureLikeCpp::new([
        CharacterEnumerationLoadOutcomeLikeCpp::Failed {
            reason: "query failed".to_owned(),
            expired_ban_cleanup_error: None,
        },
    ]);
    let (mut session, send_rx) = make_session_with_send_capacity(2);
    session.set_character_enumeration_persistence_port_like_cpp(port);

    enum_characters(&mut session).await;

    assert!(!session_is_legit_character(
        &session,
        &ObjectGuid::create_player(1, 42)
    ));
    assert!(send_rx.try_recv().is_ok());
}
