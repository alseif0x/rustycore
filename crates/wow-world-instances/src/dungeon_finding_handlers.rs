// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dungeon-finder status and blacklist handlers that only need the hub.
//!
//! C++ source of truth: `src/server/game/Handlers/LFGHandler.cpp` and
//! `MiscHandler.cpp`. Most of these opcodes answer the client from the
//! represented session state and packet publication only, so the World session
//! just builds the borrowed hub context (#1263 F5). `#1263 F5 remaining
//! families` moved the `DfGetSystemInfo` registration here as well
//! (`LFGHandler.cpp:107` `HandleDFGetSystemInfo`): its body stays in the World
//! shell while it needs the LFG dungeon catalog and the shell reward
//! projection, and the host lends that operation.

use std::sync::Arc;

use tracing::warn;
use wow_constants::ClientOpcodes;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::misc::DfGetJoinStatus;
use wow_packet::{ClientPacket, WorldPacket};
use wow_persistence::RepresentedGroupPersistencePortLikeCpp;
use wow_world_core::session::{HubMut, PacketPublicationAccessLikeCpp};

/// Borrowed inputs of one dungeon-finder handler invocation.
pub struct DungeonFindingHandlerCxLikeCpp<'a> {
    pub(crate) hub: HubMut<'a>,
    pub(crate) lfg_dungeons: Option<&'a wow_data::LfgDungeonStoreLikeCpp>,
    pub(crate) lfg_dungeons_arc: Option<Arc<wow_data::LfgDungeonStoreLikeCpp>>,
    pub(crate) area_triggers_arc: Option<Arc<wow_data::AreaTriggerStore>>,
    pub(crate) group_persistence: Option<Arc<dyn RepresentedGroupPersistencePortLikeCpp>>,
}

impl<'a> DungeonFindingHandlerCxLikeCpp<'a> {
    pub fn new(hub: HubMut<'a>) -> Self {
        Self {
            hub,
            lfg_dungeons: None,
            lfg_dungeons_arc: None,
            area_triggers_arc: None,
            group_persistence: None,
        }
    }

    #[must_use]
    pub fn with_lfg_dungeons(
        mut self,
        lfg_dungeons: Option<&'a wow_data::LfgDungeonStoreLikeCpp>,
    ) -> Self {
        self.lfg_dungeons = lfg_dungeons;
        self
    }

    #[must_use]
    pub fn with_teleport_catalogs(
        mut self,
        lfg_dungeons: Option<Arc<wow_data::LfgDungeonStoreLikeCpp>>,
        area_triggers: Option<Arc<wow_data::AreaTriggerStore>>,
    ) -> Self {
        self.lfg_dungeons_arc = lfg_dungeons;
        self.area_triggers_arc = area_triggers;
        self
    }

    pub(crate) fn into_teleport_catalogs(
        self,
    ) -> (
        Option<Arc<wow_data::LfgDungeonStoreLikeCpp>>,
        Option<Arc<wow_data::AreaTriggerStore>>,
    ) {
        (self.lfg_dungeons_arc, self.area_triggers_arc)
    }

    #[must_use]
    pub fn with_group_persistence(
        mut self,
        group_persistence: Option<Arc<dyn RepresentedGroupPersistencePortLikeCpp>>,
    ) -> Self {
        self.group_persistence = group_persistence;
        self
    }

    pub(crate) fn publication_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        self.hub.shared().core.packet_publication_access_like_cpp()
    }

    /// CMSG_DF_GET_JOIN_STATUS — C++ returns before sending anything when
    /// `Player::isUsingLfg()` is false; when queued, sends `SMSG_LFG_UPDATE_STATUS`.
    pub async fn handle_df_get_join_status(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = DfGetJoinStatus::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "DFGetJoinStatus parse failed: {error}"
            );
            return;
        }
        self.send_live_lfg_status_if_active_like_cpp(false);
    }

    /// CMSG_REQUEST_CONQUEST_FORMULA_CONSTANTS — C++ registers it as
    /// STATUS_UNHANDLED/Handle_NULL.
    pub async fn handle_request_conquest_formula_constants(&mut self, _pkt: WorldPacket) {}

    /// CMSG_REQUEST_LFG_LIST_BLACKLIST — C++ `HandleRequestLfgListBlacklist`
    /// (`LFGHandler.cpp:558-582`) backed by live `LFGMgr::GetLockedDungeons`.
    pub async fn handle_request_lfg_list_blacklist(&mut self, _pkt: WorldPacket) {
        self.send_live_lfg_list_blacklist_like_cpp();
    }

    /// CMSG_LFG_LIST_GET_STATUS — C++ always sends LFGUpdateStatus for a live
    /// player (active queue ticket or `REMOVED_FROM_QUEUE` when not queued).
    pub async fn handle_lfg_list_get_status(&mut self, _pkt: WorldPacket) {
        self.send_live_lfg_status_if_active_like_cpp(true);
    }
}

/// Builds a dungeon-finder handler context from a host's hub.
pub trait DungeonFindingHandlerHostLikeCpp<C>:
    wow_world_entities::PlayerTeleportHostLikeCpp
{
    fn dungeon_finding_handler_cx_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
    ) -> DungeonFindingHandlerCxLikeCpp<'a>;

    /// C++ `LFGHandler.cpp:107` `WorldSession::HandleDFGetSystemInfo`.
    ///
    /// `#1263 F5 remaining families`: the legacy registration closure
    /// destructured the session catalog view (`lfg_dungeons`), so the host
    /// receives that view here. The body stays in the World session.
    fn handle_df_get_system_info_with_catalog_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
        pkt: WorldPacket,
    ) -> HandlerFuture<'a, ()>;
}

fn handle_df_get_join_status_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_df_get_join_status(pkt)
            .await;
    })
}

fn handle_request_conquest_formula_constants_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_request_conquest_formula_constants(pkt)
            .await;
    })
}

fn handle_request_lfg_list_blacklist_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_request_lfg_list_blacklist(pkt)
            .await;
    })
}

fn handle_lfg_list_get_status_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_lfg_list_get_status(pkt)
            .await;
    })
}

/// `#1263 F5 remaining families`: the system-info entry that lived in the World
/// shell's `handlers/dungeon_finding/mod.rs`.
/// Routes `!request.player` directly to live `SendLfgPartyLockInfo` (`SMSG_LFG_PARTY_INFO`,
/// `LFGHandler.cpp:202-231`) while preserving player lock-info handling for `request.player`.
fn handle_df_get_system_info_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let mut probe = pkt.clone();
        if let Ok(req) = wow_packet::ClientPacket::read(&mut probe)
            .map(|r: wow_packet::packets::misc::DfGetSystemInfo| r)
            && !req.player
        {
            session
                .dungeon_finding_handler_cx_like_cpp(catalogs)
                .send_live_lfg_party_lock_info_like_cpp();
            return;
        }
        session
            .handle_df_get_system_info_with_catalog_like_cpp(catalogs, pkt)
            .await
    })
}

fn handle_df_join_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_df_join(pkt)
            .await;
    })
}

fn handle_df_leave_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_df_leave(pkt)
            .await;
    })
}

fn handle_df_proposal_response_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        let (should_teleport_local, lfg_dungeons, area_triggers) = {
            let mut cx = session.dungeon_finding_handler_cx_like_cpp(catalogs);
            let should = cx.handle_df_proposal_response(pkt).await;
            let (dungeons, triggers) = cx.into_teleport_catalogs();
            (should, dungeons, triggers)
        };
        if should_teleport_local {
            let _ = crate::lfg_teleport::execute_lfg_teleport_on_host_like_cpp(
                session,
                lfg_dungeons.as_deref(),
                area_triggers.as_deref(),
                false,
                false,
            )
            .await;
        }
    })
}

fn handle_df_set_roles_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_df_set_roles(pkt)
            .await;
    })
}

fn handle_df_boot_player_vote_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_df_boot_player_vote(pkt)
            .await;
    })
}

fn handle_df_teleport_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        let (lfg_dungeons, area_triggers) = session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .into_teleport_catalogs();
        crate::lfg_teleport::handle_df_teleport_on_host_like_cpp(
            session,
            lfg_dungeons.as_deref(),
            area_triggers.as_deref(),
            pkt,
        )
        .await;
    })
}

fn handle_lfg_list_search_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_lfg_list_search(pkt)
            .await;
    })
}

fn handle_lfg_list_leave_thunk<'a, S: DungeonFindingHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_lfg_list_leave(pkt)
            .await;
    })
}

fn handle_lfg_list_apply_to_group_thunk<
    'a,
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .dungeon_finding_handler_cx_like_cpp(catalogs)
            .handle_lfg_list_apply_to_group(pkt)
            .await;
    })
}

/// Registers the dungeon-finder status and queue handlers on the packet registry.
pub fn register_dungeon_finding_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: DungeonFindingHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfGetJoinStatus,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_df_get_join_status",
        handler: handle_df_get_join_status_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RequestConquestFormulaConstants,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_request_conquest_formula_constants",
        handler: handle_request_conquest_formula_constants_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RequestLfgListBlacklist,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_request_lfg_list_blacklist",
        handler: handle_request_lfg_list_blacklist_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LfgListGetStatus,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_lfg_list_get_status",
        handler: handle_lfg_list_get_status_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfGetSystemInfo,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_df_get_system_info",
        handler: handle_df_get_system_info_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfProposalResponse,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_df_proposal_response",
        handler: handle_df_proposal_response_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfJoin,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_df_join",
        handler: handle_df_join_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LfgListLeave,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_lfg_list_leave",
        handler: handle_lfg_list_leave_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LfgListSearch,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_lfg_list_search",
        handler: handle_lfg_list_search_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LfgListApplyToGroup,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_lfg_list_apply_to_group",
        handler: handle_lfg_list_apply_to_group_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfLeave,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_df_leave",
        handler: handle_df_leave_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfSetRoles,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_df_set_roles",
        handler: handle_df_set_roles_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfBootPlayerVote,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_df_boot_player_vote",
        handler: handle_df_boot_player_vote_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DfTeleport,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_df_teleport",
        handler: handle_df_teleport_thunk::<S, C>,
    })?;
    Ok(())
}
