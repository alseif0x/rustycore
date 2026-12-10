// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Client-state handlers that remain in the World shell.
//!
//! The client-state, telemetry, cinematic and inert movement-ack handlers and
//! their registration moved to `wow-world-lifecycle` (#1263 F5; #1363 slice A3),
//! and their standalone handler unit tests moved under `#1441` T3a. The
//! currency-flags handler body stays here because it publishes through the
//! currency/condition chain in the shell; only the few cfg(test) shims still
//! exercised by World-composition tests remain below.

use tracing::warn;
use wow_packet::ClientPacket;
use wow_packet::packets::misc::SetCurrencyFlags;

impl crate::session::WorldSession {
    pub(crate) async fn handle_set_currency_flags(&mut self, mut pkt: wow_packet::WorldPacket) {
        let packet = match SetCurrencyFlags::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.core.account_id,
                    "SetCurrencyFlags parse failed: {error}"
                );
                return;
            }
        };

        wow_world_inventory::represented_set_currency_flags_like_cpp(
            self,
            packet.currency_id,
            packet.flags,
        );
    }
}

#[cfg(test)]
mod session_shims {
    use wow_packet::WorldPacket;
    use wow_world_lifecycle::ClientStateHandlerCxLikeCpp;

    use crate::session::WorldSession;

    impl WorldSession {
        fn client_state_test_cx_like_cpp(&mut self) -> ClientStateHandlerCxLikeCpp<'_> {
            ClientStateHandlerCxLikeCpp::new(crate::session::hub_mut(self))
        }

        pub(crate) async fn handle_logout_instant(&mut self, pkt: WorldPacket) {
            self.client_state_test_cx_like_cpp()
                .handle_logout_instant(pkt)
                .await;
        }
        pub(crate) async fn handle_next_cinematic_camera(&mut self, pkt: WorldPacket) {
            self.client_state_test_cx_like_cpp()
                .handle_next_cinematic_camera(pkt)
                .await;
        }
        pub(crate) async fn handle_spawn_tracking_update(&mut self, pkt: WorldPacket) {
            self.client_state_test_cx_like_cpp()
                .handle_spawn_tracking_update(pkt)
                .await;
        }
        pub(crate) async fn handle_time_adjustment_response(&mut self, pkt: WorldPacket) {
            self.client_state_test_cx_like_cpp()
                .handle_time_adjustment_response(pkt)
                .await;
        }
        pub(crate) async fn handle_update_spell_visual(&mut self, pkt: WorldPacket) {
            self.client_state_test_cx_like_cpp()
                .handle_update_spell_visual(pkt)
                .await;
        }
        pub(crate) async fn handle_used_follow(&mut self, pkt: WorldPacket) {
            self.client_state_test_cx_like_cpp()
                .handle_used_follow(pkt)
                .await;
        }
    }
}
