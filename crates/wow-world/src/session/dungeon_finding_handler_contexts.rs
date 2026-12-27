// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World-side construction of the dungeon-finder handler context (#1263 F5).
//!
//! The instances crate owns the handlers and their context; the session only
//! lends its hub, so no session reference crosses into the handler.
//!
//! `#1263 F5 remaining families`: the adapter also lends `CMSG_DF_GET_SYSTEM_INFO`,
//! whose body stays in the World shell.

use wow_handler::HandlerFuture;
use wow_packet::WorldPacket;
use wow_world_instances::{DungeonFindingHandlerCxLikeCpp, DungeonFindingHandlerHostLikeCpp};

use crate::session::{SessionHandlerCatalogsLikeCpp, WorldSession};

impl DungeonFindingHandlerHostLikeCpp<SessionHandlerCatalogsLikeCpp> for WorldSession {
    fn dungeon_finding_handler_cx_like_cpp<'a>(
        &'a mut self,
        _catalogs: &'a SessionHandlerCatalogsLikeCpp,
    ) -> DungeonFindingHandlerCxLikeCpp<'a> {
        let group_persistence = self.lifecycle.represented_group_persistence_port_like_cpp();
        DungeonFindingHandlerCxLikeCpp::new(crate::session::hub_mut(self))
            .with_lfg_dungeons(Some(_catalogs.lfg_dungeons.as_ref()))
            .with_teleport_catalogs(
                Some(std::sync::Arc::clone(&_catalogs.lfg_dungeons)),
                Some(std::sync::Arc::clone(&_catalogs.area_triggers.destinations)),
            )
            .with_group_persistence(group_persistence)
    }

    fn handle_df_get_system_info_with_catalog_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a SessionHandlerCatalogsLikeCpp,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()> {
        Box::pin(async move {
            wow_world_social::handle_df_get_system_info_with_catalog_like_cpp(
                self,
                catalogs.lfg_dungeons.as_ref(),
                pkt,
            )
            .await
        })
    }
}
