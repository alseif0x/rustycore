// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character handler family: character undelete cooldown status
//! (`CharacterHandler.cpp:2612-2636`, Wave P2.161 / #48).

use std::sync::Arc;

use wow_packet::packets::misc::UndeleteCooldownStatusResponse;
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp, CharacterAdministrationPersistencePortLikeCpp,
};
use wow_world_core::session::SupportFeaturePolicyLikeCpp;

use crate::character_handlers::CharacterHandlerCxLikeCpp;

impl CharacterHandlerCxLikeCpp<'_> {
    /// Handle `CMSG_GET_UNDELETE_CHARACTER_COOLDOWN_STATUS` (`0x36E7`,
    /// `CharacterHandler.cpp:2612-2636`).
    pub async fn handle_get_undelete_cooldown_status(&mut self) {
        self.publication_like_cpp()
            .send_packet(&UndeleteCooldownStatusResponse::no_cooldown());
    }

    /// Real DB-backed `CMSG_GET_UNDELETE_CHARACTER_COOLDOWN_STATUS` (`CharacterHandler.cpp:2612-2636`).
    pub async fn handle_get_undelete_cooldown_status_with_policy_like_cpp(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        policy: &SupportFeaturePolicyLikeCpp,
    ) {
        let Some(port) = port else {
            self.publication_like_cpp()
                .send_packet(&UndeleteCooldownStatusResponse::no_cooldown());
            return;
        };
        let bnet_id = self.hub.shared().core.battlenet_account_id();
        let max_cooldown = policy.character_undelete_cooldown_secs;
        let current_cooldown = match port.load_last_char_undelete_like_cpp(bnet_id).await {
            CharacterAdministrationLoadOutcomeLikeCpp::Loaded(last_undelete)
                if last_undelete > 0 =>
            {
                let now = wow_world_core::session::connection_identity::unix_now() as u32;
                let expires = last_undelete.saturating_add(max_cooldown);
                expires.saturating_sub(now)
            }
            _ => 0,
        };
        self.publication_like_cpp()
            .send_packet(&UndeleteCooldownStatusResponse {
                on_cooldown: current_cooldown > 0,
                max_cooldown: max_cooldown as i32,
                current_cooldown: current_cooldown as i32,
            });
    }
}
