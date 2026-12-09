// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Travel handlers that only need the hub and the lifecycle state.
//!
//! C++ source of truth: `WorldSession::HandleSuspendTokenResponse`,
//! `WorldSession::HandleTaxiNodeStatusQuery` and the STATUS_UNHANDLED
//! `CMSG_UPDATE_AREA_TRIGGER_VISUAL`
//! (`src/server/game/Handlers/MovementHandler.cpp`). The far-transfer
//! destination, the canonical creature registry and packet delivery already
//! live in the hub/lifecycle owners, so the World session only splits its
//! lifecycle state and builds the borrowed context (#1263 F5). The world-port
//! body is in `wow_world_character`; the taxi activation and area-trigger
//! bodies are in `wow_world_instances` (#1363 slice 4d), each reached
//! through the host.
//!
//! `#1263 F5 remaining families` extended this already-owned travel registrar
//! with the three remaining travel/transfer opcodes that were still submitted
//! through the legacy inventory path in
//! `crates/wow-world/src/handlers/travel/travel.rs`:
//! `TaxiHandler.cpp:167` `HandleActivateTaxiOpcode`,
//! `MiscHandler.cpp:478` `HandleAreaTriggerOpcode` and
//! `MovementHandler.cpp:44`/`:49`
//! `HandleMoveWorldportAckOpcode`/`HandleMoveWorldportAck`. All three drive the
//! same represented travel transitions this owner already coordinates — the
//! taxi request record, the area-trigger teleport and the world-port
//! destination attach — so no new owner was declared. `Opcodes.cpp` fixes
//! `CMSG_ACTIVATE_TAXI` `:147` (`STATUS_LOGGEDIN`, `PROCESS_THREADSAFE`),
//! `CMSG_AREA_TRIGGER` `:160` (`STATUS_LOGGEDIN`, `PROCESS_INPLACE`) and
//! `CMSG_WORLD_PORT_RESPONSE` `:1019` (`STATUS_TRANSFER`,
//! `PROCESS_THREADUNSAFE`).

use tracing::{info, warn};
use wow_constants::ClientOpcodes;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::misc::{
    EnableTaxiNode, NewWorld, SetTaxiBenchmarkMode, TaxiQueryAvailableNodes,
    TaxiRequestEarlyLanding,
};
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_world_core::session::{HubMut, SessionState};
use wow_world_lifecycle::SessionLifecycleState;

/// Borrowed inputs of one travel handler invocation.
pub struct TravelHandlerCxLikeCpp<'a> {
    hub: HubMut<'a>,
    lifecycle: &'a mut SessionLifecycleState,
}

impl<'a> TravelHandlerCxLikeCpp<'a> {
    pub fn new(hub: HubMut<'a>, lifecycle: &'a mut SessionLifecycleState) -> Self {
        Self { hub, lifecycle }
    }

    /// CMSG_SUSPEND_TOKEN_RESPONSE — the client confirms the suspended token
    /// while a far teleport is pending.
    ///
    /// C++ `WorldSession::HandleSuspendTokenResponse` (MovementHandler.cpp:239)
    /// replies with SMSG_NEW_WORLD so the client loads the destination map; only
    /// then does the client send CMSG_WORLD_PORT_RESPONSE. Without this step the
    /// client sits on the loading screen at 0%.
    pub async fn handle_suspend_token_response(&mut self, _pkt: WorldPacket) {
        if self.hub.shared().core.state == SessionState::Disconnecting {
            return;
        }
        if !self
            .hub
            .shared()
            .represented_far_teleport_pending_like_cpp()
        {
            return;
        }
        let Some((new_map, new_pos)) = self.lifecycle.pending_teleport_like_cpp(self.hub.shared())
        else {
            return;
        };
        let packet = NewWorld {
            map_id: new_map,
            pos: new_pos,
            reason: 16, // C++ Player.h NEW_WORLD_NORMAL (not the seamless value 21).
        };
        if self
            .hub
            .shared()
            .core
            .realm_route_tx()
            .send(ServerPacket::to_bytes(&packet))
            .is_err()
        {
            self.hub.core.kick("worldport NewWorld could not be queued");
            return;
        }
        self.lifecycle
            .recovery_new_world_sent_like_cpp(&mut self.hub);
        info!(
            account = self.hub.shared().core.account_id,
            map = new_map,
            "[FAR_TELEPORT] SuspendTokenResponse -> sent SMSG_NEW_WORLD (client now loads destination map)"
        );
    }

    /// CMSG_TAXI_NODE_STATUS_QUERY — answer the flight-master status of a unit.
    pub async fn handle_taxi_node_status_query(&mut self, mut pkt: WorldPacket) {
        let unit_guid = match pkt.read_packed_guid() {
            Ok(guid) => guid,
            Err(_) => {
                warn!("TaxiNodeStatusQuery: failed to read unit GUID");
                return;
            }
        };
        crate::taxi_flight::send_taxi_node_status_like_cpp(&mut self.hub, unit_guid);
    }

    /// CMSG_ENABLE_TAXI_NODE — discover the nearest flightmaster node without
    /// opening the taxi map (`TaxiHandler.cpp:34-43`).
    pub async fn handle_enable_taxi_node(&mut self, mut pkt: WorldPacket) {
        let packet = match EnableTaxiNode::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!("EnableTaxiNode parse failed: {error}");
                return;
            }
        };
        let _ = crate::taxi_flight::send_learn_new_taxi_node_like_cpp(&mut self.hub, packet.unit);
    }

    /// CMSG_TAXI_QUERY_AVAILABLE_NODES — learn the flightmaster node if new,
    /// otherwise open the available taxi destinations map (`TaxiHandler.cpp:71-90`).
    pub async fn handle_taxi_query_available_nodes(&mut self, mut pkt: WorldPacket) {
        let packet = match TaxiQueryAvailableNodes::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!("TaxiQueryAvailableNodes parse failed: {error}");
                return;
            }
        };
        if crate::taxi_flight::send_learn_new_taxi_node_like_cpp(&mut self.hub, packet.unit) {
            return;
        }
        crate::taxi_flight::send_taxi_menu_like_cpp(&mut self.hub, packet.unit);
    }

    /// CMSG_TAXI_REQUEST_EARLY_LANDING — shorten a multi-hop flight to land at
    /// the next stop (`TaxiHandler.cpp:229-239`).
    pub async fn handle_taxi_request_early_landing(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = TaxiRequestEarlyLanding::read(&mut pkt) {
            warn!("TaxiRequestEarlyLanding parse failed: {error}");
            return;
        }
        let _ = crate::taxi_flight::request_taxi_early_landing_like_cpp(&mut self.hub);
    }

    /// CMSG_UPDATE_AREA_TRIGGER_VISUAL — C++ registers it as
    /// STATUS_UNHANDLED/Handle_NULL.
    pub async fn handle_update_area_trigger_visual(&mut self, _pkt: WorldPacket) {}

    /// CMSG_SET_TAXI_BENCHMARK_MODE — toggles the represented benchmark flag.
    ///
    /// Returns whether the registry state must be re-published by the host; the
    /// World session still owns that sequence. C++ `Player::SetTaxiBenchmarkMode`
    /// reads the flag back after the update, but the handler ignores the result.
    pub async fn handle_set_taxi_benchmark_mode(&mut self, mut pkt: WorldPacket) -> bool {
        let packet = match SetTaxiBenchmarkMode::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "SetTaxiBenchmarkMode parse failed: {error}"
                );
                return false;
            }
        };

        let Some(guid) = self.hub.shared().core.player_guid() else {
            return false;
        };
        let changed = self
            .hub
            .core
            .mutate_canonical_player_like_cpp(|player| {
                if packet.enable {
                    player.set_player_flag(
                        wow_world_core::session::PLAYER_FLAGS_TAXI_BENCHMARK_LIKE_CPP,
                    );
                } else {
                    player.remove_player_flag(
                        wow_world_core::session::PLAYER_FLAGS_TAXI_BENCHMARK_LIKE_CPP,
                    );
                }
            })
            .is_some();
        let _ = guid;
        changed
    }
}

/// Builds a travel handler context from a host's lifecycle state and hub.
pub trait TravelHandlerHostLikeCpp<C> {
    fn travel_handler_cx_like_cpp<'a>(&'a mut self, catalogs: &'a C) -> TravelHandlerCxLikeCpp<'a>;

    /// Re-publishes the registry state after a taxi benchmark flag change; the
    /// World session still owns the registry-sync providers.
    fn sync_player_registry_state_after_taxi_benchmark_change_like_cpp(&mut self);

    /// C++ `TaxiHandler.cpp:167` `HandleActivateTaxiOpcode`.
    ///
    /// The legacy registration closure did not read the catalog view, so this
    /// entry point does not carry it.
    fn handle_activate_taxi<'a>(&'a mut self, pkt: WorldPacket) -> HandlerFuture<'a, ()>;

    /// C++ `MiscHandler.cpp:478` `HandleAreaTriggerOpcode`.
    ///
    /// The legacy registration closure destructured the session catalog view
    /// (`area_triggers`), so the host receives that view here.
    fn handle_area_trigger_with_catalogs_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()>;

    /// C++ `MovementHandler.cpp:44` `HandleMoveWorldportAckOpcode` and `:49`
    /// `HandleMoveWorldportAck`.
    ///
    /// The legacy registration closure destructured the session catalog view
    /// (`creature_spawns`, `player_bootstrap.trait_node_entries`,
    /// `id_generators.item`), so the host receives that view here.
    fn handle_world_port_response_with_catalogs_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()>;
}

fn handle_suspend_token_response_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_suspend_token_response(pkt)
            .await;
    })
}

fn handle_taxi_node_status_query_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_taxi_node_status_query(pkt)
            .await;
    })
}

fn handle_enable_taxi_node_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_enable_taxi_node(pkt)
            .await;
    })
}

fn handle_taxi_query_available_nodes_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_taxi_query_available_nodes(pkt)
            .await;
    })
}

fn handle_taxi_request_early_landing_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_taxi_request_early_landing(pkt)
            .await;
    })
}

fn handle_update_area_trigger_visual_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_update_area_trigger_visual(pkt)
            .await;
    })
}

/// Registers the travel handlers on the packet registry.
fn handle_set_taxi_benchmark_mode_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let changed = session
            .travel_handler_cx_like_cpp(catalogs)
            .handle_set_taxi_benchmark_mode(pkt)
            .await;
        if changed {
            session.sync_player_registry_state_after_taxi_benchmark_change_like_cpp();
        }
    })
}

fn handle_activate_taxi_thunk<'a, S, C>(
    session: &'a mut S,
    _catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move { session.handle_activate_taxi(pkt).await })
}

fn handle_area_trigger_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .handle_area_trigger_with_catalogs_like_cpp(catalogs, pkt)
            .await
    })
}

fn handle_world_port_response_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .handle_world_port_response_with_catalogs_like_cpp(catalogs, pkt)
            .await
    })
}

pub fn register_travel_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: TravelHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SuspendTokenResponse,
        status: SessionStatus::Transfer,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_suspend_token_response",
        handler: handle_suspend_token_response_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::TaxiNodeStatusQuery,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_taxi_node_status_query",
        handler: handle_taxi_node_status_query_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::EnableTaxiNode,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_enable_taxi_node",
        handler: handle_enable_taxi_node_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::TaxiQueryAvailableNodes,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_taxi_query_available_nodes",
        handler: handle_taxi_query_available_nodes_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::TaxiRequestEarlyLanding,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_taxi_request_early_landing",
        handler: handle_taxi_request_early_landing_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::UpdateAreaTriggerVisual,
        status: SessionStatus::Authed,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_update_area_trigger_visual",
        handler: handle_update_area_trigger_visual_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetTaxiBenchmarkMode,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_set_taxi_benchmark_mode",
        handler: handle_set_taxi_benchmark_mode_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ActivateTaxi,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_activate_taxi",
        handler: handle_activate_taxi_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AreaTrigger,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_area_trigger",
        handler: handle_area_trigger_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::WorldPortResponse,
        status: SessionStatus::Transfer,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_world_port_response",
        handler: handle_world_port_response_thunk::<S, C>,
    })?;
    Ok(())
}
