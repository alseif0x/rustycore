// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Group leadership and assistant handler packet bodies.
//!
//! C++ source of truth: `GroupHandler.cpp` for `HandleSetPartyLeader`,
//! `HandleSetAssistantLeader`, `HandleSetEveryoneIsAssistant` and
//! `HandleSetPartyAssignment`. This is the cross-domain slice of the group
//! family: the transitions read the social group registry and persist their
//! intents through the lifecycle owner, so the World session only builds the
//! borrowed social, lifecycle and hub context (#1263 F5). The invite/leave/
//! convert/subgroup handlers and their registry-sync helper stay in the World
//! shell for later slices.

mod invites;
mod membership;

use crate::InstanceState;
use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::WorldPacket;
use wow_packet::packets::party::PartyCommandResult;
use wow_social::group::{GROUP_TYPE_NONE_LIKE_CPP, GroupInfo, GroupPersistenceIntentLikeCpp};
use wow_world_core::session::{
    GroupInvitePolicyLikeCpp, HubMut, HubRef, PacketPublicationAccessLikeCpp,
};
use wow_world_lifecycle::SessionLifecycleState;
use wow_world_loot::LootState;
use wow_world_social::SessionSocialLimits;

/// Resolve C++ `Player::m_group` through the hub's generation-checked canonical
/// Player handle. An unresolved owner never falls back in production;
/// `consumer_test` is the caller's World-test flag (World passes `cfg!(test)`).
pub fn resolved_group_guid_like_cpp(
    hub: wow_world_core::session::HubRef<'_>,
    social: &SessionSocialLimits,
    consumer_test: bool,
) -> Option<u64> {
    let owner = hub.core.player_group_owner_access_like_cpp();
    social.resolved_group_guid_with_access_like_cpp(&owner, consumer_test)
}

/// Deferred publication tail for one group transition.
///
/// C++ runs the registry-state sync (`Player::SetGroup`/`SetSubGroup`) and the
/// visible-gameobject refresh inside the same operation that mutates the group,
/// between the canonical transition and the final packets. Those two providers
/// still live in the World session, so the owner returns the exact remaining
/// sequence and the host runs it in place, preserving the C++ order.
pub enum GroupPublicationTailLikeCpp {
    /// Nothing left to publish.
    None,
    /// Only the visible-gameobject/spell-click refresh remains.
    VisibilityOnly,
    /// Publish the updated party state without a registry sync.
    PartyUpdateOnly { group: GroupInfo },
    /// Sync the registry state, then publish the updated party state.
    SyncThenPartyUpdate { group: GroupInfo },
    /// Sync, refresh visibility, then send `SMSG_GROUP_UNINVITE`.
    SyncThenVisibilityThenGroupUninvite,
    /// Sync, refresh visibility, send `SMSG_GROUP_UNINVITE`, then teleport the leaving
    /// player out of `dungeon_map_id` to `bg_entry_point` (`LFGScripts.cpp:198-199`).
    SyncThenVisibilityThenGroupUninviteWithLfgTeleportOut { dungeon_map_id: u32 },
    /// Sync, refresh visibility, then send `SMSG_GROUP_DESTROYED` and the
    /// destroyed party update for `group_guid`.
    SyncThenVisibilityThenGroupDestroyed { group_guid: u64 },
    /// Refresh visibility, persist the accepted-invite intents, then publish the
    /// updated party state.
    VisibilityThenPersistThenPartyUpdate {
        group: GroupInfo,
        group_guid: u64,
        persistence: Vec<GroupPersistenceIntentLikeCpp>,
        refresh_visible_gameobjects_or_spellclicks: bool,
    },
}

/// C++ `WorldSession::GetPlayerMapAndInstance` projection for the invite gate.
pub fn current_player_party_invite_map_instance_like_cpp(
    hub: HubRef<'_>,
    registry: &wow_world_core::player_directory::PlayerRegistry,
    player_guid: ObjectGuid,
) -> (u16, u32) {
    if let Some(key) = hub.core.current_canonical_player_map_key_like_cpp() {
        return (key.map_id.min(u32::from(u16::MAX)) as u16, key.instance_id);
    }

    registry
        .group_presence(player_guid)
        .map(|entry| (entry.map_id, entry.instance_id))
        .unwrap_or_else(|| (hub.core.player_map_id_like_cpp(), 0))
}

/// Borrowed inputs of one group leadership/assistant handler invocation.
pub struct GroupHandlerCxLikeCpp<'a> {
    social: &'a mut SessionSocialLimits,
    lifecycle: &'a SessionLifecycleState,
    loot: &'a mut LootState,
    instances: &'a InstanceState,
    policy: &'a GroupInvitePolicyLikeCpp,
    lfg_dungeons: Option<&'a wow_data::LfgDungeonStoreLikeCpp>,
    hub: HubMut<'a>,
    /// The host's World-test flag (World passes `cfg!(test)`).
    world_test_consumer: bool,
}

impl<'a> GroupHandlerCxLikeCpp<'a> {
    pub fn new(
        social: &'a mut SessionSocialLimits,
        lifecycle: &'a SessionLifecycleState,
        loot: &'a mut LootState,
        instances: &'a InstanceState,
        policy: &'a GroupInvitePolicyLikeCpp,
        hub: HubMut<'a>,
        world_test_consumer: bool,
    ) -> Self {
        Self {
            social,
            lifecycle,
            loot,
            instances,
            policy,
            lfg_dungeons: None,
            hub,
            world_test_consumer,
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

    fn resolved_group_guid_like_cpp(&self) -> Option<u64> {
        resolved_group_guid_like_cpp(self.hub.shared(), self.social, self.world_test_consumer)
    }

    fn publication_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        self.hub.shared().core.packet_publication_access_like_cpp()
    }

    fn apply_group_subgroup_like_cpp(&mut self, group_guid: u64, subgroup: u8) -> bool {
        self.resolved_group_guid_like_cpp() == Some(group_guid)
            && self
                .social
                .set_owned_player_group_like_cpp(&mut self.hub, Some((group_guid, subgroup)))
    }

    /// C++ `WorldSession::HandleLeaveGroupOpcode`.
    ///
    /// Returns `(registry_sync, visibility_refresh)`: the two publications that
    /// still belong to the World session run in the host after the owner's
    /// canonical removal.

    /// C++ `WorldSession::SendPartyResult(..., PARTY_OP_INVITE, ...)`.
    fn send_party_result_like_cpp(&self, name: String, result: u8) {
        self.publication_like_cpp()
            .send_packet_realm(&PartyCommandResult {
                name,
                command: 0, // Invite
                result,
                result_data: 0,
                result_guid: ObjectGuid::EMPTY,
            });
    }

    /// C++ `WorldSession::SendPartyResult(..., PARTY_OP_UNINVITE, ...)`.
    fn send_party_uninvite_result_like_cpp(&self, result: u8) {
        self.publication_like_cpp()
            .send_packet_realm(&PartyCommandResult {
                name: String::new(),
                command: 1, // C++ PARTY_OP_UNINVITE
                result,
                result_data: 0,
                // C++ `WorldSession::SendPartyResult` always leaves `ResultGUID`
                // empty (`GroupHandler.cpp:53`).
                result_guid: ObjectGuid::EMPTY,
            });
    }

    /// C++ `Player::SetGroup(nullptr)` + `ClearSubGroup` for the sender.
    fn detach_self_from_group_like_cpp(&mut self, group_category: u8) {
        self.social
            .set_owned_player_group_like_cpp(&mut self.hub, None);
        self.social
            .clear_represented_group_subgroup_like_cpp(&mut self.hub);
        self.social.send_player_party_type_update_like_cpp(
            self.hub.shared(),
            group_category,
            GROUP_TYPE_NONE_LIKE_CPP,
        );
    }
}

/// Builds a group handler context from a host's social and lifecycle state plus hub.
pub trait GroupHandlerHostLikeCpp<C> {
    fn group_handler_cx_like_cpp<'a>(&'a mut self, catalogs: &'a C) -> GroupHandlerCxLikeCpp<'a>;

    /// Runs the deferred publication tail in C++ order. The registry-state
    /// sync and the visibility refresh still need the World session's stats,
    /// loot, control and map providers, so the host executes them in place.
    fn run_group_publication_tail_like_cpp<'a>(
        &'a mut self,
        tail: GroupPublicationTailLikeCpp,
    ) -> HandlerFuture<'a, ()>;
}

fn handle_set_party_leader_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_set_party_leader(pkt)
            .await;
    })
}

fn handle_set_assistant_leader_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_set_assistant_leader(pkt)
            .await;
    })
}

fn handle_set_everyone_is_assistant_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_set_everyone_is_assistant(pkt)
            .await;
    })
}

fn handle_set_party_assignment_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_set_party_assignment(pkt)
            .await;
    })
}

/// Registers the group leadership/assistant handlers on the packet registry.
fn handle_change_sub_group_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let tail = session
            .group_handler_cx_like_cpp(catalogs)
            .handle_change_sub_group(pkt)
            .await;
        session.run_group_publication_tail_like_cpp(tail).await;
    })
}

fn handle_swap_sub_groups_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let tail = session
            .group_handler_cx_like_cpp(catalogs)
            .handle_swap_sub_groups(pkt)
            .await;
        session.run_group_publication_tail_like_cpp(tail).await;
    })
}

fn handle_leave_group_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let tail = session
            .group_handler_cx_like_cpp(catalogs)
            .handle_leave_group(pkt)
            .await;
        session.run_group_publication_tail_like_cpp(tail).await;
    })
}

fn handle_convert_raid_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let tail = session
            .group_handler_cx_like_cpp(catalogs)
            .handle_convert_raid(pkt)
            .await;
        session.run_group_publication_tail_like_cpp(tail).await;
    })
}

fn handle_party_uninvite_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let tail = session
            .group_handler_cx_like_cpp(catalogs)
            .handle_party_uninvite(pkt)
            .await;
        session.run_group_publication_tail_like_cpp(tail).await;
    })
}

fn handle_party_invite_response_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let tail = session
            .group_handler_cx_like_cpp(catalogs)
            .handle_party_invite_response(pkt)
            .await;
        session.run_group_publication_tail_like_cpp(tail).await;
    })
}

fn handle_random_roll_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_random_roll(pkt)
            .await;
    })
}

fn handle_opt_out_of_loot_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_opt_out_of_loot(pkt)
            .await;
    })
}

fn handle_party_invite_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .group_handler_cx_like_cpp(catalogs)
            .handle_party_invite(pkt)
            .await;
    })
}

pub fn register_group_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: GroupHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetPartyLeader,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_set_party_leader",
        handler: handle_set_party_leader_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetAssistantLeader,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_set_assistant_leader",
        handler: handle_set_assistant_leader_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetEveryoneIsAssistant,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_set_everyone_is_assistant",
        handler: handle_set_everyone_is_assistant_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetPartyAssignment,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_set_party_assignment",
        handler: handle_set_party_assignment_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ChangeSubGroup,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_change_sub_group",
        handler: handle_change_sub_group_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SwapSubGroups,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_swap_sub_groups",
        handler: handle_swap_sub_groups_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::LeaveGroup,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_leave_group",
        handler: handle_leave_group_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ConvertRaid,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_convert_raid",
        handler: handle_convert_raid_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PartyUninvite,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_party_uninvite",
        handler: handle_party_uninvite_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PartyInviteResponse,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_party_invite_response",
        handler: handle_party_invite_response_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RandomRoll,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_random_roll",
        handler: handle_random_roll_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::OptOutOfLoot,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::Inplace,
        handler_name: "handle_opt_out_of_loot",
        handler: handle_opt_out_of_loot_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PartyInvite,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_party_invite",
        handler: handle_party_invite_thunk::<S, C>,
    })?;
    Ok(())
}
