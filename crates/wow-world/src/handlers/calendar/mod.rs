// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Calendar packet handlers.
//!
//! The calendar handlers and their registration moved to `wow-world-social`
//! under #1263 F5, and the calendar unit tests moved to `wow-world-social`
//! under `#1441` T2. Only `handle_calendar_get_num_pending` remains here as a
//! test-only shim for `unit_tests/handlers/chat/tests/channels.rs`.

#[cfg(test)]
mod session_shims {
    use crate::session::WorldSession;

    impl WorldSession {
        pub(crate) async fn handle_calendar_get_num_pending(
            &mut self,
            _pkt: wow_packet::WorldPacket,
        ) {
            self.build_calendar_handler_cx_like_cpp()
                .handle_calendar_get_num_pending(_pkt)
                .await;
        }
    }
}
