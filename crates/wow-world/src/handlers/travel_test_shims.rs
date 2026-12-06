// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Test-only travel forwards to `wow_world_instances` (#1363 slice 4d).

#![cfg(test)]

use crate::session::WorldSession;
use wow_packet::WorldPacket;
use wow_world_instances::handle_area_trigger_with_catalogs_like_cpp as handle_at;

impl WorldSession {
    pub(crate) async fn handle_area_trigger(&mut self, pkt: WorldPacket) {
        let catalogs = self.area_trigger_catalogs_for_test_like_cpp();
        let gens = self.id_generators_for_test_like_cpp();
        handle_at(self, &catalogs, gens.item.as_ref(), pkt).await;
    }
}
