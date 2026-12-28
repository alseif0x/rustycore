// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! NPC handlers for the C++ `NPCHandler.cpp` family.
//!
//! C++ source of truth: `src/server/game/Handlers/NPCHandler.cpp`
//! (`HandleTabardVendorActivateOpcode`, `HandleSpiritHealerActivate` and
//! `HandleRequestStabledPets`, the handlers behind
//! `CMSG_TABARD_VENDOR_ACTIVATE`, `CMSG_SPIRIT_HEALER_ACTIVATE` and
//! `CMSG_REQUEST_STABLED_PETS`). The family owns the packet bodies and the
//! represented interaction gate they enforce. More of the NPC family lands
//! later; the account-scoped session core and the represented NPC interaction
//! access already live in the Core hub, so the World session only builds the
//! borrowed context (#1263 F5).

use tracing::{debug, info, warn};
use wow_constants::ClientOpcodes;
use wow_constants::unit::{NPCFlags1, NPCFlags2};
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::misc::{
    NpcInteractionOpenResult, RequestStabledPets, SpiritHealerActivate,
};
use wow_packet::packets::world_services::BlackMarketOpen;
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::HubMut;

/// Borrowed inputs of one NPC handler invocation.
pub struct NpcHandlerCxLikeCpp<'a> {
    hub: HubMut<'a>,
}

impl<'a> NpcHandlerCxLikeCpp<'a> {
    pub fn new(hub: HubMut<'a>) -> Self {
        Self { hub }
    }

    /// CMSG_TABARD_VENDOR_ACTIVATE — player talks to a tabard designer.
    /// C++ refs: `HandleTabardVendorActivateOpcode` /
    /// `SendTabardVendorActivate` (`Handlers/NPCHandler.cpp:49-91`).
    pub async fn handle_tabard_vendor_activate(&mut self, mut pkt: wow_packet::WorldPacket) {
        use wow_packet::packets::misc::NpcInteractionOpenResult;
        let guid = pkt
            .read_packed_guid()
            .unwrap_or(wow_core::ObjectGuid::EMPTY);
        info!(
            "TabardVendorActivate {:?} account {}",
            guid,
            self.hub.shared().core.account_id
        );
        self.hub
            .core
            .send_packet(&NpcInteractionOpenResult::new(guid, 14)); // GuildTabardVendor
    }

    /// CMSG_SPIRIT_HEALER_ACTIVATE — ghost uses spirit healer.
    /// C++ ref: `WorldSession::HandleSpiritHealerActivate`.
    pub async fn handle_spirit_healer_activate(
        &mut self,
        mut pkt: wow_packet::WorldPacket,
    ) -> bool {
        let request = match SpiritHealerActivate::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "SpiritHealerActivate parse failed: {error}"
                );
                return false;
            }
        };

        let Some(_healer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                request.healer,
                NPCFlags1::SPIRIT_HEALER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                healer = ?request.healer,
                "SpiritHealerActivate ignored without represented spirit healer"
            );
            return false;
        };

        debug!(
            account = self.hub.shared().core.account_id,
            healer = ?request.healer,
            "SpiritHealerActivate validated"
        );
        true
    }

    /// CMSG_REQUEST_STABLED_PETS — player opens stable master UI.
    /// C++ ref: `WorldSession::HandleRequestStabledPets`.
    pub async fn handle_request_stabled_pets(&mut self, mut pkt: wow_packet::WorldPacket) {
        let request = match RequestStabledPets::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "RequestStabledPets parse failed: {error}"
                );
                return;
            }
        };

        // C++ `WorldSession::HandleRequestStabledPets` (`NPCHandler.cpp:406-420`):
        // validate stablemaster (`CheckStableMaster`), clear Feign Death (`66`) &
        // Mounted (`78`) auras, and hydrate `PetStable` from persistence (no locks across `.await`).
        let Some(_npc) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                request.stable_master,
                NPCFlags1::STABLE_MASTER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                stable_master = ?request.stable_master,
                "RequestStabledPets ignored: stable master check failed"
            );
            return;
        };

        let _ = self.hub.core.with_owned_player_mut_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            auras.remove_auras_by_type_like_cpp(66); // SPELL_AURA_FEIGN_DEATH
            auras.remove_auras_by_type_like_cpp(78); // SPELL_AURA_MOUNTED
        });

        let hydrated = wow_world_core::session::hydrate_session_pet_stable_from_directory_like_cpp(
            &mut self.hub,
        )
        .await;
        // C++ `WorldSession::HandleRequestStabledPets` (`NPCHandler.cpp:419`) ->
        // `_player->SetStableMaster(packet.StableMaster)` (`Player.cpp:27731-27739`):
        // record the active stable master on canonical `Player` state and publish
        // `ActivePlayerData::PetStable` VALUES update so the client opens `PetStableFrame`.
        let _ = self.hub.core.with_owned_player_mut_like_cpp(|player| {
            player.gameplay_state_mut().pet_lifecycle.stable_master = request.stable_master;
        });
        self.hub
            .shared()
            .send_active_player_pet_stable_update_like_cpp(request.stable_master, true);
        debug!(
            account = self.hub.shared().core.account_id,
            stable_master = ?request.stable_master,
            hydrated_pets = ?hydrated,
            "RequestStabledPets validated, hydrated, and published PetStable"
        );
    }

    /// `CMSG_BLACK_MARKET_OPEN` (`0x352B`, `BlackMarketHandler.cpp:27-50`).
    pub async fn handle_black_market_open(&mut self, mut pkt: wow_packet::WorldPacket) {
        let request = match BlackMarketOpen::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "BlackMarketOpen parse failed: {error}"
                );
                return;
            }
        };
        let Some(_npc) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                request.guid,
                NPCFlags1::BLACK_MARKET.bits(),
                NPCFlags2::BLACK_MARKET_VIEW.bits(),
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                npc = ?request.guid,
                "BlackMarketOpen ignored without represented black-market NPC"
            );
            return;
        };
        self.hub.core.send_packet(&NpcInteractionOpenResult {
            npc: request.guid,
            interaction_type: 27, // PlayerInteractionType::BlackMarketAuctioneer
            success: false,
        });
    }
}

/// Builds an NPC handler context from a host's hub.
pub trait NpcHandlerHostLikeCpp<C> {
    fn npc_handler_cx_like_cpp<'a>(&'a mut self, catalogs: &'a C) -> NpcHandlerCxLikeCpp<'a>;
    fn send_spirit_resurrect<'a>(&'a mut self, catalogs: &'a C) -> HandlerFuture<'a, ()>;
}

fn handle_tabard_vendor_activate_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: NpcHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .npc_handler_cx_like_cpp(catalogs)
            .handle_tabard_vendor_activate(pkt)
            .await;
    })
}

fn handle_spirit_healer_activate_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: NpcHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let accepted = {
            let mut context = session.npc_handler_cx_like_cpp(catalogs);
            context.handle_spirit_healer_activate(pkt).await
        };
        if accepted {
            session.send_spirit_resurrect(catalogs).await;
        }
    })
}

fn handle_request_stabled_pets_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: NpcHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .npc_handler_cx_like_cpp(catalogs)
            .handle_request_stabled_pets(pkt)
            .await;
    })
}

fn handle_black_market_open_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: NpcHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .npc_handler_cx_like_cpp(catalogs)
            .handle_black_market_open(pkt)
            .await;
    })
}

pub fn register_npc_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: NpcHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::TabardVendorActivate,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_tabard_vendor_activate",
        handler: handle_tabard_vendor_activate_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SpiritHealerActivate,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_spirit_healer_activate",
        handler: handle_spirit_healer_activate_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RequestStabledPets,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_request_stabled_pets",
        handler: handle_request_stabled_pets_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::BlackMarketOpen,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_black_market_open",
        handler: handle_black_market_open_thunk::<S, C>,
    })?;
    Ok(())
}
