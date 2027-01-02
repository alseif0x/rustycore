// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Test-fixture entry point for the character rename handler moved to
//! `wow-world-character` (#1263 F5, #1363 A5). Dispatches through the
//! registered production thunk.

use wow_constants::ClientOpcodes;
use wow_packet::WorldPacket;
use wow_packet::packets::character::CharacterRenameRequest;

use crate::session::WorldSession;

async fn dispatch_registered_like_cpp(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("registered character handler");
    #[cfg(test)]
    let catalogs = crate::handlers::test_support::s14::handler_catalogs(session);
    #[cfg(not(test))]
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, pkt).await;
}

impl WorldSession {
    pub async fn handle_character_rename_request(&mut self, pkt: CharacterRenameRequest) {
        dispatch_registered_like_cpp(
            self,
            ClientOpcodes::CharacterRenameRequest,
            character_rename_request_wire_like_cpp(&pkt),
        )
        .await;
    }
}

/// `CMSG_CHARACTER_RENAME_REQUEST` body, mirroring
/// `CharacterRenameRequest::read` so a caller that holds the parsed request can
/// still enter through the registered production thunk.
fn character_rename_request_wire_like_cpp(pkt: &CharacterRenameRequest) -> WorldPacket {
    let mut wire = WorldPacket::new_empty();
    wire.write_packed_guid(&pkt.guid);
    wire.write_bits(pkt.new_name.len() as u32, 6);
    wire.flush_bits();
    wire.write_string(&pkt.new_name);
    wire
}
