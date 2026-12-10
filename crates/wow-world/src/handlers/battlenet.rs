// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Battle.net handler registration metadata test (runtime handler tests live
//! in `wow-world-lifecycle/unit_tests/battlenet_tests.rs`).

#[cfg(test)]
mod tests {
    use wow_constants::ClientOpcodes;
    use wow_handler::{PacketProcessing, SessionStatus};

    #[test]
    fn change_realm_ticket_handler_metadata_matches_cpp() {
        let entry = crate::session::registry::registered_handler_entries_like_cpp()
            .into_iter()
            .find(|entry| entry.opcode == ClientOpcodes::ChangeRealmTicket)
            .expect("ChangeRealmTicket handler entry");

        assert_eq!(entry.status, SessionStatus::Authed);
        assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
        assert_eq!(entry.handler_name, "handle_change_realm_ticket");
    }
}
