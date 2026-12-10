// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Support, GM-ticket and client object-update handlers.
//!
//! The support handlers, their registration, and their runtime unit tests live
//! in `wow-world-lifecycle` (#1263 F5; #1441 T3a). Only
//! `handle_gm_ticket_get_case_status` remains here as a test-only shim for
//! `unit_tests/handlers/chat/tests/channels.rs`.

#[cfg(test)]
mod session_shims {
    use wow_packet::WorldPacket;
    use wow_world_lifecycle::SupportHandlerCxLikeCpp;

    use crate::session::WorldSession;

    impl WorldSession {
        pub(crate) async fn handle_gm_ticket_get_case_status(&mut self, pkt: WorldPacket) {
            let policy = self.support_feature_policy_for_test_like_cpp();
            let (lifecycle, hub) = crate::session::split_lifecycle_mut(self);
            SupportHandlerCxLikeCpp::new(lifecycle, hub, &policy)
                .handle_gm_ticket_get_case_status(pkt)
                .await;
        }
    }
}

#[cfg(test)]
#[path = "../../../unit_tests/handlers/support/tests/mod.rs"]
mod tests;
