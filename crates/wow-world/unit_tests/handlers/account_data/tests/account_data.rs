// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Remaining account-data / addon-filter WorldSession test (lifecycle
//! account-data, addon-list, and CUF-profile tests live in
//! `wow-world-lifecycle/unit_tests/account_data_tests.rs`).

use super::*;

#[tokio::test]
async fn unregister_all_addon_prefixes_preserves_filter_flag_like_cpp() {
    let (mut session, _send_rx) = make_session();
    session
        .social
        .set_addon_filter_for_test_like_cpp(vec!["ABC".to_string()], true);
    assert!(session.social.is_addon_registered_like_cpp("ABC"));

    session
        .handle_chat_unregister_all_addon_prefixes(WorldPacket::from_bytes(&[]))
        .await;

    assert!(
        session
            .social
            .registered_addon_prefixes_for_test_like_cpp()
            .is_empty()
    );
    assert!(
        session
            .social
            .addon_message_filter_enabled_for_test_like_cpp()
    );
    assert!(!session.social.is_addon_registered_like_cpp("ABC"));
}
