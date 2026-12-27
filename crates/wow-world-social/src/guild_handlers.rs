// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild invitation handler packet bodies.
//!
//! C++ source of truth: `WorldSession::HandleGuildDeclineInvitation`,
//! `HandleAcceptGuildInvite` and `HandleGuildSetAchievementTracking`
//! (`GuildHandler.cpp`). The family owns the packet bodies and the canonical
//! guild-state transitions; the World session only builds the borrowed social
//! state plus hub context (#1263 F5). The guild-bank handlers live in the
//! application crate. The auto-decline handler reports whether the canonical
//! Player flag changed so the host re-publishes the registry state at the
//! original point (`HandleDeclineGuildInvites`, `GuildHandler.cpp`).

use tracing::warn;
use wow_constants::ClientOpcodes;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::misc::{
    AcceptGuildInvite, DeclineGuildInvites, GuildBankRemainingWithdrawMoney,
    GuildSetAchievementTracking,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::{HubMut, global_guild_achievement_registry_like_cpp};

use crate::SessionSocialLimits;

/// Borrowed inputs of one guild invitation handler invocation.
pub struct GuildHandlerCxLikeCpp<'a> {
    social: &'a mut SessionSocialLimits,
    pub(crate) hub: HubMut<'a>,
}

impl<'a> GuildHandlerCxLikeCpp<'a> {
    pub fn new(social: &'a mut SessionSocialLimits, hub: HubMut<'a>) -> Self {
        Self { social, hub }
    }

    /// CMSG_DECLINE_GUILD_INVITES — toggle `PLAYER_FLAGS_AUTO_DECLINE_GUILD`.
    ///
    /// Returns whether the canonical Player was mutated; the host then
    /// re-publishes the registry state, as the World session did inline.
    pub async fn handle_decline_guild_invites(&mut self, mut pkt: WorldPacket) -> bool {
        let request = match DeclineGuildInvites::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DeclineGuildInvites parse failed: {error}"
                );
                return false;
            }
        };

        if self.hub.shared().core.player_guid().is_none() {
            return false;
        }

        self.hub
            .core
            .mutate_canonical_player_like_cpp(|player| {
                if request.allow {
                    player.set_player_flag(crate::PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP);
                } else {
                    player.remove_player_flag(crate::PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP);
                }
            })
            .is_some()
    }

    fn player_guild_state_snapshot_like_cpp(&self) -> Option<wow_entities::PlayerGuildState> {
        crate::player_guild_state_snapshot_like_cpp(&self.hub.shared(), self.social)
    }

    fn accept_guild_invitation_like_cpp(&mut self) -> bool {
        let Some(state) = self.player_guild_state_snapshot_like_cpp() else {
            return false;
        };
        if !state.authority_complete || state.guild_id.is_some() {
            return false;
        }

        let Some(guild_id) = state.invited_guild_id else {
            return false;
        };
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = guild_id;

        #[cfg(any(test, feature = "test-fixtures"))]
        self.social
            .record_represented_guild_accept_invite_for_test_like_cpp(guild_id);
        true
    }

    fn decline_guild_invitation_like_cpp(&mut self) -> bool {
        let Some(state) = self.player_guild_state_snapshot_like_cpp() else {
            return false;
        };
        if !state.authority_complete || state.guild_id.is_some() {
            return false;
        }

        let canonical = self
            .hub
            .core
            .with_owned_player_mut_like_cpp(|player| player.clear_guild_invitation_like_cpp())
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if !canonical && self.hub.core.player_handle_like_cpp.is_none() {
            return self
                .mutate_player_guild_state_like_cpp(|state| state.invited_guild_id = None)
                .is_some();
        }
        canonical
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    fn mutate_player_guild_state_like_cpp<R>(
        &mut self,
        f: impl FnOnce(&mut wow_entities::PlayerGuildState) -> R,
    ) -> Option<R> {
        crate::mutate_player_guild_state_for_test_like_cpp(&self.hub.shared(), self.social, f)
    }

    /// `CMSG_GUILD_SET_ACHIEVEMENT_TRACKING` (`0x306F`, `GuildHandler.cpp:596-600`,
    /// `Guild::HandleSetAchievementTracking`, `Guild.cpp:1407-1437`).
    /// Silent when the player is not a member of a live guild in `GuildRegistry`.
    pub async fn handle_guild_set_achievement_tracking(&mut self, mut pkt: WorldPacket) {
        let request = match GuildSetAchievementTracking::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildSetAchievementTracking parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let (Some(player_guid), Some(reg)) =
            (core.player_guid(), core.directory.guild_registry.as_ref())
        else {
            return;
        };
        let Some(guild_id) = reg.guild_id_for_player(&player_guid) else {
            return;
        };
        let update = global_guild_achievement_registry_like_cpp()
            .set_member_tracked_achievements_like_cpp(
                guild_id,
                player_guid,
                &request.achievement_ids,
                core.directory.criteria_tree_catalog.as_deref(),
                core.account_state.timezone_offset_minutes,
            );
        core.send_packet_realm(&update);
    }

    /// `CMSG_GUILD_BANK_REMAINING_WITHDRAW_MONEY_QUERY` (`GuildHandler.cpp:223`,
    /// `Guild::SendMoneyInfo`, `Guild.cpp:2253-2266`).
    /// Silent when the player is not a member of a live guild in `GuildRegistry`.
    pub async fn handle_guild_bank_remaining_withdraw_money_query(&mut self, _pkt: WorldPacket) {
        let core = self.hub.shared().core;
        let (Some(player_guid), Some(reg)) =
            (core.player_guid(), core.directory.guild_registry.as_ref())
        else {
            return;
        };
        let Some(guild) = reg.get_by_player(&player_guid) else {
            return;
        };
        let remaining_withdraw_money = guild.member_remaining_money_like_cpp(&player_guid);
        core.send_packet_realm(&GuildBankRemainingWithdrawMoney {
            remaining_withdraw_money,
        });
    }

    /// Send `SMSG_ALL_GUILD_ACHIEVEMENTS` (`Guild::SendLoginInfo` -> `SendAllData`,
    /// `Guild.cpp:2302`) over `CONNECTION_TYPE_REALM` for `guild_id`.
    pub fn send_guild_achievements_all_data_like_cpp(&self, guild_id: u64) {
        let core = self.hub.shared().core;
        let packet = global_guild_achievement_registry_like_cpp()
            .build_all_guild_achievements_packet_like_cpp(
                guild_id,
                core.account_state.timezone_offset_minutes,
            );
        core.send_packet_realm(&packet);
    }

    pub async fn handle_guild_decline_invitation(&mut self, _pkt: WorldPacket) {
        self.decline_guild_invite_in_registry_like_cpp();
        self.decline_guild_invitation_like_cpp();
    }

    pub async fn handle_accept_guild_invite(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = AcceptGuildInvite::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "AcceptGuildInvite parse failed: {error}"
            );
            return;
        }

        if self.accept_guild_invite_in_registry_like_cpp().await {
            return;
        }
        self.accept_guild_invitation_like_cpp();
    }
}

/// Builds a guild invitation handler context from a host's social state and hub.
pub trait GuildHandlerHostLikeCpp<C> {
    fn guild_handler_cx_like_cpp<'a>(&'a mut self, catalogs: &'a C) -> GuildHandlerCxLikeCpp<'a>;

    /// Re-publishes the registry state after a guild-flag change; the host
    /// owns the registry-sync participants.
    fn sync_player_registry_state_after_guild_change_like_cpp(&mut self);
}

fn handle_decline_guild_invites_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        let changed = session
            .guild_handler_cx_like_cpp(catalogs)
            .handle_decline_guild_invites(pkt)
            .await;
        if changed {
            session.sync_player_registry_state_after_guild_change_like_cpp();
        }
    })
}

fn handle_guild_set_achievement_tracking_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_handler_cx_like_cpp(catalogs)
            .handle_guild_set_achievement_tracking(pkt)
            .await;
    })
}

fn handle_guild_bank_remaining_withdraw_money_query_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_handler_cx_like_cpp(catalogs)
            .handle_guild_bank_remaining_withdraw_money_query(pkt)
            .await;
    })
}

fn handle_guild_decline_invitation_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_handler_cx_like_cpp(catalogs)
            .handle_guild_decline_invitation(pkt)
            .await;
    })
}

fn handle_accept_guild_invite_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: GuildHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .guild_handler_cx_like_cpp(catalogs)
            .handle_accept_guild_invite(pkt)
            .await;
    })
}

fn handle_query_guild_info_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_query_guild_info(pkt)
            .await
    })
}
fn handle_guild_get_roster_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_get_roster(pkt)
            .await
    })
}
fn handle_guild_get_ranks_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_get_ranks(pkt)
            .await
    })
}
fn handle_guild_event_log_query_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_event_log_query(pkt)
            .await
    })
}
fn handle_guild_permissions_query_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_permissions_query(pkt)
            .await
    })
}
fn handle_guild_invite_by_name_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_invite_by_name(pkt)
            .await
    })
}
fn handle_guild_auto_decline_invitation_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_auto_decline_invitation(pkt)
            .await
    })
}
fn handle_guild_leave_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move { s.guild_handler_cx_like_cpp(c).handle_guild_leave(pkt).await })
}
fn handle_guild_officer_remove_member_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_officer_remove_member(pkt)
            .await
    })
}
fn handle_guild_promote_member_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_promote_member(pkt)
            .await
    })
}
fn handle_guild_demote_member_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_demote_member(pkt)
            .await
    })
}
fn handle_guild_assign_member_rank_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_assign_member_rank(pkt)
            .await
    })
}
fn handle_guild_set_guild_master_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_set_guild_master(pkt)
            .await
    })
}
fn handle_guild_replace_guild_master_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_replace_guild_master(pkt)
            .await
    })
}
fn handle_who_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move { s.guild_handler_cx_like_cpp(c).handle_who(pkt).await })
}
fn handle_who_is_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move { s.guild_handler_cx_like_cpp(c).handle_who_is(pkt).await })
}
fn handle_guild_delete_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_delete(pkt)
            .await
    })
}
fn handle_guild_update_motd_text_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_update_motd_text(pkt)
            .await
    })
}
fn handle_guild_update_info_text_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_update_info_text(pkt)
            .await
    })
}
fn handle_guild_set_member_note_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_set_member_note(pkt)
            .await
    })
}
fn handle_guild_add_rank_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_add_rank(pkt)
            .await
    })
}
fn handle_guild_delete_rank_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_delete_rank(pkt)
            .await
    })
}
fn handle_guild_shift_rank_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_shift_rank(pkt)
            .await
    })
}
fn handle_guild_set_rank_permissions_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_guild_set_rank_permissions(pkt)
            .await
    })
}
fn handle_save_guild_emblem_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_save_guild_emblem(pkt)
            .await
    })
}
fn handle_petition_show_list_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_petition_show_list(pkt)
            .await
    })
}
fn handle_petition_buy_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_petition_buy(pkt)
            .await
    })
}
fn handle_petition_show_signatures_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_petition_show_signatures(pkt)
            .await
    })
}
fn handle_offer_petition_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_offer_petition(pkt)
            .await
    })
}
fn handle_turn_in_petition_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_turn_in_petition(pkt)
            .await
    })
}
fn handle_petition_rename_guild_thunk<'a, S: GuildHandlerHostLikeCpp<C> + Send, C: Sync>(
    s: &'a mut S,
    c: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        s.guild_handler_cx_like_cpp(c)
            .handle_petition_rename_guild(pkt)
            .await
    })
}

/// Registers the guild handlers on the packet registry.
pub fn register_guild_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: GuildHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildSetAchievementTracking,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_set_achievement_tracking",
        handler: handle_guild_set_achievement_tracking_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildDeclineInvitation,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_decline_invitation",
        handler: handle_guild_decline_invitation_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AcceptGuildInvite,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_accept_guild_invite",
        handler: handle_accept_guild_invite_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DeclineGuildInvites,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_decline_guild_invites",
        handler: handle_decline_guild_invites_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildBankRemainingWithdrawMoneyQuery,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_bank_remaining_withdraw_money_query",
        handler: handle_guild_bank_remaining_withdraw_money_query_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::QueryGuildInfo,
        status: SessionStatus::Authed,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_query_guild_info",
        handler: handle_query_guild_info_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildGetRoster,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_get_roster",
        handler: handle_guild_get_roster_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildGetRanks,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_get_ranks",
        handler: handle_guild_get_ranks_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildEventLogQuery,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_event_log_query",
        handler: handle_guild_event_log_query_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildPermissionsQuery,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_permissions_query",
        handler: handle_guild_permissions_query_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildInviteByName,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_invite_by_name",
        handler: handle_guild_invite_by_name_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildAutoDeclineInvitation,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_auto_decline_invitation",
        handler: handle_guild_auto_decline_invitation_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildLeave,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_leave",
        handler: handle_guild_leave_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildOfficerRemoveMember,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_officer_remove_member",
        handler: handle_guild_officer_remove_member_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildPromoteMember,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_promote_member",
        handler: handle_guild_promote_member_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildDemoteMember,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_demote_member",
        handler: handle_guild_demote_member_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildAssignMemberRank,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_assign_member_rank",
        handler: handle_guild_assign_member_rank_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildSetGuildMaster,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_set_guild_master",
        handler: handle_guild_set_guild_master_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildReplaceGuildMaster,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_replace_guild_master",
        handler: handle_guild_replace_guild_master_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::Who,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadSafe,
        handler_name: "handle_who",
        handler: handle_who_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::WhoIs,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_who_is",
        handler: handle_who_is_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildDelete,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_delete",
        handler: handle_guild_delete_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildUpdateMotdText,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_update_motd_text",
        handler: handle_guild_update_motd_text_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildUpdateInfoText,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_update_info_text",
        handler: handle_guild_update_info_text_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildSetMemberNote,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_set_member_note",
        handler: handle_guild_set_member_note_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildAddRank,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_add_rank",
        handler: handle_guild_add_rank_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildDeleteRank,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_delete_rank",
        handler: handle_guild_delete_rank_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildShiftRank,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_shift_rank",
        handler: handle_guild_shift_rank_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::GuildSetRankPermissions,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_guild_set_rank_permissions",
        handler: handle_guild_set_rank_permissions_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SaveGuildEmblem,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_save_guild_emblem",
        handler: handle_save_guild_emblem_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetitionShowList,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_petition_show_list",
        handler: handle_petition_show_list_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetitionBuy,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_petition_buy",
        handler: handle_petition_buy_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetitionShowSignatures,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_petition_show_signatures",
        handler: handle_petition_show_signatures_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::OfferPetition,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_offer_petition",
        handler: handle_offer_petition_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::TurnInPetition,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_turn_in_petition",
        handler: handle_turn_in_petition_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::PetitionRenameGuild,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_petition_rename_guild",
        handler: handle_petition_rename_guild_thunk::<S, C>,
    })?;
    Ok(())
}
