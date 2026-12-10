// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Test-only entry point for `handle_text_emote` (World-composition text-emote
//! scenarios). Single-session chat/channel tests live in `wow-world-social`.
#![cfg(test)]
use crate::session::WorldSession;

impl WorldSession {
    #[cfg(test)]
    pub(crate) async fn handle_text_emote(&mut self, pkt: wow_packet::WorldPacket) {
        let emotes_text = self
            .emotes_text_store_for_test_like_cpp()
            .cloned()
            .unwrap_or_else(|| std::sync::Arc::new(wow_data::EmotesTextStore::from_entries([])));
        let emotes = self
            .emotes_store_for_test_like_cpp()
            .cloned()
            .unwrap_or_else(|| std::sync::Arc::new(wow_data::EmotesStore::from_entries([])));
        let chat_policy = self.chat_policy_catalogs_for_test_like_cpp();
        wow_world_social::handle_text_emote_with_catalogs_like_cpp(
            self,
            emotes_text.as_ref(),
            emotes.as_ref(),
            &chat_policy,
            pkt,
        )
        .await;
    }
}
