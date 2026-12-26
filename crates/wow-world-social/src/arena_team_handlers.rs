// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Arena team packet handlers wired to the live `ArenaTeamRegistryLikeCpp`
//! backend (`3.4.3.54261` wire parity, Track A Hold 4).
//!
//! All 8 `CMSG_ARENA_TEAM_*` / `CMSG_QUERY_ARENA_TEAM` packets follow the exact
//! `3.4.3.54261` client layouts (`0x140764370..0x140764560`) and emit exact
//! `SMSG_ARENA_TEAM_{ROSTER,INVITE,EVENT,COMMAND_RESULT,STATS}` (`0x2760..0x2764`)
//! and `SMSG_QUERY_ARENA_TEAM_RESPONSE` (`0x2920`) packets over `REALM`.
//!
//! To keep `wow-world-social` free of a direct Cargo edge to `wow-world-instances`,
//! `wow-world/src/arena_team_backend.rs` installs the process-wide adapter via
//! [`install_arena_team_backend_like_cpp`].

use std::sync::Arc;

use tracing::{debug, warn};
use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::packets::misc::{
    ArenaTeamAccept, ArenaTeamDecline, ArenaTeamDisband, ArenaTeamLeader, ArenaTeamLeave,
    ArenaTeamRemove, ArenaTeamRoster, QueryArenaTeam,
};
use wow_packet::packets::track_a_social_pvp::{
    ArenaTeamCommandResultPkt, ArenaTeamEventPkt, ArenaTeamRosterMemberPkt, ArenaTeamRosterPkt,
    QueryArenaTeamResponsePkt, arena_team_command, arena_team_event,
};
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_persistence::ArenaPetPersistenceOutcomeLikeCpp;
use wow_world_core::session::HubMut;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};

use crate::SessionSocialLimits;
use crate::arena_team_types::arena_team_backend_like_cpp;
pub use crate::arena_team_types::{
    ArenaTeamBackendLikeCpp, ArenaTeamMemberSnapshotLikeCpp, ArenaTeamSnapshotLikeCpp,
    ERR_ARENA_TEAM_DECLINED_INVITE_LIKE_CPP, ERR_ARENA_TEAM_LEADER_LEAVE_S_LIKE_CPP,
    install_arena_team_backend_like_cpp, send_arena_team_invite_like_cpp,
};

/// Borrowed inputs of one arena-team handler invocation.
pub struct ArenaTeamHandlerCxLikeCpp<'a> {
    pub(crate) hub: HubMut<'a>,
    social: &'a mut SessionSocialLimits,
    backend_override: Option<Arc<dyn ArenaTeamBackendLikeCpp>>,
}

impl<'a> ArenaTeamHandlerCxLikeCpp<'a> {
    pub fn new(hub: HubMut<'a>, social: &'a mut SessionSocialLimits) -> Self {
        Self {
            hub,
            social,
            backend_override: None,
        }
    }

    /// Attach an explicit per-invocation backend (used by isolated unit tests).
    #[must_use]
    pub fn with_backend_like_cpp(mut self, backend: Arc<dyn ArenaTeamBackendLikeCpp>) -> Self {
        self.backend_override = Some(backend);
        self
    }

    pub(crate) fn backend_like_cpp(&self) -> Option<Arc<dyn ArenaTeamBackendLikeCpp>> {
        self.backend_override
            .clone()
            .or_else(arena_team_backend_like_cpp)
    }

    fn player_name_like_cpp(&self) -> String {
        let core = self.hub.shared().core;
        if let Some(name) = core.with_owned_player_like_cpp(|p| p.unit().world().name().to_owned())
            && !name.is_empty()
        {
            return name;
        }
        if let Some(guid) = core.player_guid() {
            if let Some(who) = online_who_players_from_core_like_cpp(core)
                .into_iter()
                .find(|w| w.guid == guid)
            {
                return who.name;
            }
            return format!("Player#{}", guid.counter());
        }
        String::new()
    }

    fn resolve_member_name_like_cpp(&self, guid: ObjectGuid) -> String {
        let core = self.hub.shared().core;
        if core.player_guid() == Some(guid) {
            return self.player_name_like_cpp();
        }
        online_who_players_from_core_like_cpp(core)
            .into_iter()
            .find(|w| w.guid == guid)
            .map(|w| w.name)
            .unwrap_or_else(|| format!("Player#{}", guid.counter()))
    }

    fn build_roster_pkt_like_cpp(&self, team: &ArenaTeamSnapshotLikeCpp) -> ArenaTeamRosterPkt {
        let core = self.hub.shared().core;
        let online = online_who_players_from_core_like_cpp(core);
        let virtual_realm = core.virtual_realm_address();
        let self_guid = core.player_guid();
        let self_name = self.player_name_like_cpp();
        let members = team
            .members
            .iter()
            .map(|m| {
                let who = online.iter().find(|w| w.guid == m.guid);
                let is_self = self_guid == Some(m.guid);
                let (is_online, class_id, name) = if let Some(w) = who {
                    (1u8, w.class, w.name.clone())
                } else if is_self {
                    (1u8, 0u8, self_name.clone())
                } else {
                    (0u8, 0u8, format!("Player#{}", m.guid.counter()))
                };
                ArenaTeamRosterMemberPkt {
                    guid: m.guid,
                    online: is_online,
                    virtual_realm_address: virtual_realm,
                    class_id,
                    role: u8::from(m.guid != team.captain_guid),
                    week_games: u32::from(m.week_games),
                    week_wins: u32::from(m.week_wins),
                    season_games: u32::from(m.season_games),
                    season_wins: u32::from(m.season_wins),
                    personal_rating: u32::from(m.personal_rating),
                    name,
                    opt_float_60: None,
                    opt_float_68: None,
                }
            })
            .collect();
        ArenaTeamRosterPkt {
            team_id: team.team_id,
            team_size: u32::from(team.team_type),
            rating: u32::from(team.rating),
            week_games: u32::from(team.week_games),
            week_wins: u32::from(team.week_wins),
            season_games: u32::from(team.season_games),
            season_wins: u32::from(team.season_wins),
            rank: team.rank,
            flag_40: false,
            members,
        }
    }

    fn send_command_result_like_cpp(
        &self,
        command: u8,
        error: u8,
        team_name: String,
        player_name: String,
    ) {
        self.hub
            .shared()
            .core
            .send_packet_realm(&ArenaTeamCommandResultPkt {
                command,
                error,
                team_name,
                player_name,
            });
    }

    fn broadcast_realm_to_guids_like_cpp(&self, guids: &[ObjectGuid], pkt: &impl ServerPacket) {
        let core = self.hub.shared().core;
        let bytes = pkt.to_bytes();
        let delivered_via_registry =
            send_realm_packet_to_guids_from_core_like_cpp(core, guids, &bytes);
        if !delivered_via_registry && core.player_guid().is_some_and(|me| guids.contains(&me)) {
            core.send_raw_packet_realm(&bytes);
        }
    }

    fn parse_pkt<T: ClientPacket>(&self, pkt: &mut WorldPacket, label: &str) -> Option<T> {
        match T::read(pkt) {
            Ok(req) => Some(req),
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "{label} parse failed: {error}"
                );
                None
            }
        }
    }

    fn resolve_actor_team(
        &self,
        team_id: u32,
        label: &str,
    ) -> Option<(
        Arc<dyn ArenaTeamBackendLikeCpp>,
        ObjectGuid,
        ArenaTeamSnapshotLikeCpp,
    )> {
        let (Some(backend), Some(player_guid)) = (
            self.backend_like_cpp(),
            self.hub.shared().core.player_guid(),
        ) else {
            debug!(
                account = self.hub.shared().core.account_id,
                team_id, "{label} ignored without represented arena-team backend"
            );
            return None;
        };
        let team = backend.get_team(team_id)?;
        Some((backend, player_guid, team))
    }

    pub async fn handle_arena_team_roster(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamRoster>(&mut pkt, "ArenaTeamRoster") else {
            return;
        };
        // Verified in 3.4.3.54261 (`0x141bb0a20..0x141bb0b1a` + live capture):
        // the client sends bracket slot index `0` (2v2), `1` (3v3), or `2` (5v5)
        // in `CMSG_ARENA_TEAM_ROSTER` (`0x36B8`). Resolve by the logged-in
        // player's bracket slot for `0..=2`, and by direct `team_id` for `> 2`.
        let wanted_bracket_type = match request.team_id {
            0 => Some(2u8),
            1 => Some(3u8),
            2 => Some(5u8),
            _ => None,
        };
        let team = self.backend_like_cpp().and_then(|backend| {
            if let Some(team_type) = wanted_bracket_type
                && let Some(player_guid) = self.hub.shared().core.player_guid()
            {
                return backend
                    .find_player_teams(player_guid)
                    .into_iter()
                    .find(|t| t.team_type == team_type);
            }
            backend.get_team(request.team_id)
        });
        let Some(team) = team else {
            debug!(
                account = self.hub.shared().core.account_id,
                team_index_or_id = request.team_id,
                "ArenaTeamRoster ignored for unknown team or empty bracket slot"
            );
            return;
        };

        let roster = self.build_roster_pkt_like_cpp(&team);
        self.hub.shared().core.send_packet_realm(&roster);
    }

    pub async fn handle_arena_team_accept(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamAccept>(&mut pkt, "ArenaTeamAccept") else {
            return;
        };
        let invited_id = self
            .social
            .represented_arena_team_id_invited_like_cpp(self.hub.shared());
        let team_id = if invited_id != 0 {
            invited_id
        } else {
            u32::try_from(request.team_guid.counter()).unwrap_or(0)
        };
        let Some(backend) = self.backend_like_cpp() else {
            debug!(
                account = self.hub.shared().core.account_id,
                "ArenaTeamAccept ignored without represented arena-team backend"
            );
            return;
        };
        let Some(team) = backend.get_team(team_id) else {
            debug!(
                account = self.hub.shared().core.account_id,
                team_id, "ArenaTeamAccept ignored for unknown team"
            );
            return;
        };

        self.social
            .set_represented_arena_team_id_invited_like_cpp(&mut self.hub, 0);

        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let player_name = self.player_name_like_cpp();

        let already_in_bracket = backend
            .find_player_teams(player_guid)
            .iter()
            .any(|existing| existing.team_type == team.team_type);
        if already_in_bracket {
            self.send_command_result_like_cpp(
                arena_team_command::INVITE_SS,
                arena_team_command::ERR_ALREADY_IN_ARENA_TEAM,
                team.name,
                player_name,
            );
            return;
        }
        if team.members.len() >= team.max_members_like_cpp() {
            self.send_command_result_like_cpp(
                arena_team_command::INVITE_SS,
                arena_team_command::ERR_TOO_MANY_MEMBERS_S,
                team.name,
                player_name,
            );
            return;
        }

        if let Some(port) = self.hub.shared().core.directory.arena_persistence.clone() {
            let outcome = port
                .add_arena_member_like_cpp(team_id, player_guid.counter() as u64, 0)
                .await;
            if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
                self.send_command_result_like_cpp(
                    arena_team_command::INVITE_SS,
                    arena_team_command::ERR_INTERNAL,
                    team.name,
                    player_name,
                );
                return;
            }
        }

        let Some(updated) = backend.add_member(team_id, player_guid) else {
            return;
        };
        let recipients = updated.member_guids_like_cpp();
        self.broadcast_realm_to_guids_like_cpp(
            &recipients,
            &ArenaTeamEventPkt {
                event_id: arena_team_event::JOINED_SS,
                params: [player_name, updated.name.clone(), String::new()],
            },
        );
        self.broadcast_realm_to_guids_like_cpp(&recipients, &updated.to_stats_pkt_like_cpp());
        let roster = self.build_roster_pkt_like_cpp(&updated);
        self.hub.shared().core.send_packet_realm(&roster);
    }

    pub async fn handle_arena_team_decline(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamDecline>(&mut pkt, "ArenaTeamDecline") else {
            return;
        };
        let invited_id = self
            .social
            .represented_arena_team_id_invited_like_cpp(self.hub.shared());
        self.social
            .set_represented_arena_team_id_invited_like_cpp(&mut self.hub, 0);

        if request.inviter_guid.is_empty()
            || self.hub.shared().core.player_guid() == Some(request.inviter_guid)
        {
            return;
        }
        let team_id = if invited_id != 0 {
            invited_id
        } else {
            u32::try_from(request.team_guid.counter()).unwrap_or(0)
        };
        let Some(team) = self
            .backend_like_cpp()
            .and_then(|backend| backend.get_team(team_id))
        else {
            return;
        };
        let feedback = ArenaTeamCommandResultPkt {
            command: arena_team_command::INVITE_SS,
            error: ERR_ARENA_TEAM_DECLINED_INVITE_LIKE_CPP,
            team_name: team.name,
            player_name: self.player_name_like_cpp(),
        };
        let _ = send_realm_packet_to_guids_from_core_like_cpp(
            self.hub.shared().core,
            &[request.inviter_guid],
            &feedback.to_bytes(),
        );
    }

    pub async fn handle_arena_team_leave(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamLeave>(&mut pkt, "ArenaTeamLeave") else {
            return;
        };
        let Some((backend, player_guid, team)) =
            self.resolve_actor_team(request.team_id, "ArenaTeamLeave")
        else {
            return;
        };
        let player_name = self.player_name_like_cpp();
        if !team.members.iter().any(|m| m.guid == player_guid) {
            self.send_command_result_like_cpp(
                arena_team_command::QUIT_S,
                arena_team_command::ERR_PLAYER_NOT_IN_TEAM,
                team.name,
                player_name,
            );
            return;
        }
        if team.captain_guid == player_guid && team.members.len() > 1 {
            self.send_command_result_like_cpp(
                arena_team_command::QUIT_S,
                ERR_ARENA_TEAM_LEADER_LEAVE_S_LIKE_CPP,
                team.name,
                player_name,
            );
            return;
        }

        let disbanding = team.members.len() <= 1;
        let previous_members = team.member_guids_like_cpp();
        if let Some(port) = self.hub.shared().core.directory.arena_persistence.clone() {
            let outcome = if disbanding {
                port.delete_arena_team_like_cpp(request.team_id).await
            } else {
                port.remove_arena_member_like_cpp(request.team_id, player_guid.counter() as u64)
                    .await
            };
            if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
                self.send_command_result_like_cpp(
                    arena_team_command::QUIT_S,
                    arena_team_command::ERR_INTERNAL,
                    team.name,
                    player_name,
                );
                return;
            }
        }

        if disbanding {
            let _ = backend.disband_team(request.team_id);
            self.broadcast_realm_to_guids_like_cpp(
                &previous_members,
                &ArenaTeamEventPkt {
                    event_id: arena_team_event::DISBANDED_S,
                    params: [player_name.clone(), team.name.clone(), String::new()],
                },
            );
        } else if let Some(updated) = backend.remove_member(request.team_id, player_guid) {
            self.broadcast_realm_to_guids_like_cpp(
                &previous_members,
                &ArenaTeamEventPkt {
                    event_id: arena_team_event::LEAVED_SS,
                    params: [player_name.clone(), updated.name.clone(), String::new()],
                },
            );
            self.broadcast_realm_to_guids_like_cpp(
                &updated.member_guids_like_cpp(),
                &updated.to_stats_pkt_like_cpp(),
            );
        }
        self.send_command_result_like_cpp(
            arena_team_command::QUIT_S,
            arena_team_command::ERR_OK,
            team.name,
            player_name,
        );
    }

    fn require_captain_and_member_like_cpp(
        &self,
        command: u8,
        team: &ArenaTeamSnapshotLikeCpp,
        actor_guid: ObjectGuid,
        actor_name: &str,
        target_guid: ObjectGuid,
    ) -> bool {
        if team.captain_guid != actor_guid {
            self.send_command_result_like_cpp(
                command,
                arena_team_command::ERR_PERMISSIONS,
                team.name.clone(),
                actor_name.to_owned(),
            );
            return false;
        }
        if target_guid == team.captain_guid || !team.members.iter().any(|m| m.guid == target_guid) {
            self.send_command_result_like_cpp(
                command,
                arena_team_command::ERR_PLAYER_NOT_IN_TEAM,
                team.name.clone(),
                self.resolve_member_name_like_cpp(target_guid),
            );
            return false;
        }
        true
    }

    pub async fn handle_arena_team_remove(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamRemove>(&mut pkt, "ArenaTeamRemove") else {
            return;
        };
        let Some((backend, player_guid, team)) =
            self.resolve_actor_team(request.team_id, "ArenaTeamRemove")
        else {
            return;
        };
        let actor_name = self.player_name_like_cpp();
        if !self.require_captain_and_member_like_cpp(
            arena_team_command::QUIT_S,
            &team,
            player_guid,
            &actor_name,
            request.target_guid,
        ) {
            return;
        }

        let target_name = self.resolve_member_name_like_cpp(request.target_guid);
        let recipients = team.member_guids_like_cpp();
        if let Some(port) = self.hub.shared().core.directory.arena_persistence.clone() {
            let outcome = port
                .remove_arena_member_like_cpp(request.team_id, request.target_guid.counter() as u64)
                .await;
            if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
                self.send_command_result_like_cpp(
                    arena_team_command::QUIT_S,
                    arena_team_command::ERR_INTERNAL,
                    team.name,
                    target_name,
                );
                return;
            }
        }

        let Some(updated) = backend.remove_member(request.team_id, request.target_guid) else {
            return;
        };
        self.broadcast_realm_to_guids_like_cpp(
            &recipients,
            &ArenaTeamEventPkt {
                event_id: arena_team_event::REMOVE_SSS,
                params: [target_name, updated.name.clone(), actor_name],
            },
        );
        self.broadcast_realm_to_guids_like_cpp(
            &updated.member_guids_like_cpp(),
            &updated.to_stats_pkt_like_cpp(),
        );
    }

    pub async fn handle_arena_team_disband(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamDisband>(&mut pkt, "ArenaTeamDisband") else {
            return;
        };
        let Some((backend, player_guid, team)) =
            self.resolve_actor_team(request.team_id, "ArenaTeamDisband")
        else {
            return;
        };
        let actor_name = self.player_name_like_cpp();
        if team.captain_guid != player_guid {
            self.send_command_result_like_cpp(
                arena_team_command::QUIT_S,
                arena_team_command::ERR_PERMISSIONS,
                team.name,
                actor_name,
            );
            return;
        }
        let recipients = team.member_guids_like_cpp();
        if let Some(port) = self.hub.shared().core.directory.arena_persistence.clone() {
            let outcome = port.delete_arena_team_like_cpp(request.team_id).await;
            if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
                self.send_command_result_like_cpp(
                    arena_team_command::QUIT_S,
                    arena_team_command::ERR_INTERNAL,
                    team.name,
                    actor_name,
                );
                return;
            }
        }

        let Some(disbanded) = backend.disband_team(request.team_id) else {
            return;
        };
        self.broadcast_realm_to_guids_like_cpp(
            &recipients,
            &ArenaTeamEventPkt {
                event_id: arena_team_event::DISBANDED_S,
                params: [actor_name, disbanded.name, String::new()],
            },
        );
    }

    pub async fn handle_arena_team_leader(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<ArenaTeamLeader>(&mut pkt, "ArenaTeamLeader") else {
            return;
        };
        let Some((backend, player_guid, team)) =
            self.resolve_actor_team(request.team_id, "ArenaTeamLeader")
        else {
            return;
        };
        let actor_name = self.player_name_like_cpp();
        if !self.require_captain_and_member_like_cpp(
            arena_team_command::FOUNDER_S,
            &team,
            player_guid,
            &actor_name,
            request.target_guid,
        ) {
            return;
        }

        let target_name = self.resolve_member_name_like_cpp(request.target_guid);
        if let Some(port) = self.hub.shared().core.directory.arena_persistence.clone() {
            let outcome = port
                .update_arena_captain_like_cpp(
                    request.team_id,
                    request.target_guid.counter() as u64,
                )
                .await;
            if !matches!(outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed) {
                self.send_command_result_like_cpp(
                    arena_team_command::FOUNDER_S,
                    arena_team_command::ERR_INTERNAL,
                    team.name,
                    target_name,
                );
                return;
            }
        }

        let Some(updated) = backend.set_captain(request.team_id, request.target_guid) else {
            return;
        };
        self.broadcast_realm_to_guids_like_cpp(
            &updated.member_guids_like_cpp(),
            &ArenaTeamEventPkt {
                event_id: arena_team_event::LEADER_CHANGED_SSS,
                params: [actor_name, target_name, updated.name],
            },
        );
    }

    pub async fn handle_query_arena_team(&mut self, mut pkt: WorldPacket) {
        let Some(request) = self.parse_pkt::<QueryArenaTeam>(&mut pkt, "QueryArenaTeam") else {
            return;
        };
        let Some(backend) = self.backend_like_cpp() else {
            debug!(
                account = self.hub.shared().core.account_id,
                team_id = request.team_id,
                "QueryArenaTeam ignored without represented arena-team backend"
            );
            return;
        };

        let core = self.hub.shared().core;
        if let Some(team) = backend.get_team(request.team_id) {
            core.send_packet_realm(&team.to_query_response_pkt_like_cpp());
            core.send_packet_realm(&team.to_stats_pkt_like_cpp());
        } else {
            core.send_packet_realm(&QueryArenaTeamResponsePkt {
                team_id: request.team_id,
                data: None,
            });
        }
    }
}

/// Builds an arena-team handler context from a host's social state and hub.
pub trait ArenaTeamHandlerHostLikeCpp<C> {
    fn arena_team_handler_cx_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
    ) -> ArenaTeamHandlerCxLikeCpp<'a>;
}

fn handle_arena_team_roster_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_roster(pkt)
            .await;
    })
}

fn handle_arena_team_accept_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_accept(pkt)
            .await;
    })
}

fn handle_arena_team_decline_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_decline(pkt)
            .await;
    })
}

fn handle_arena_team_leave_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_leave(pkt)
            .await;
    })
}

fn handle_arena_team_remove_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_remove(pkt)
            .await;
    })
}

fn handle_arena_team_disband_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_disband(pkt)
            .await;
    })
}

fn handle_arena_team_leader_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_arena_team_leader(pkt)
            .await;
    })
}

fn handle_query_arena_team_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_query_arena_team(pkt)
            .await;
    })
}

fn handle_inspect_pvp_thunk<'a, S: ArenaTeamHandlerHostLikeCpp<C> + Send, C: Sync>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_inspect_pvp(pkt)
            .await;
    })
}

fn handle_request_crowd_control_spell_thunk<
    'a,
    S: ArenaTeamHandlerHostLikeCpp<C> + Send,
    C: Sync,
>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()> {
    Box::pin(async move {
        session
            .arena_team_handler_cx_like_cpp(catalogs)
            .handle_request_crowd_control_spell(pkt)
            .await;
    })
}

/// Registers the arena-team handlers on the packet registry.
pub fn register_arena_team_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: ArenaTeamHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamRoster,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_roster",
        handler: handle_arena_team_roster_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamAccept,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_accept",
        handler: handle_arena_team_accept_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamDecline,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_decline",
        handler: handle_arena_team_decline_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamLeave,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_leave",
        handler: handle_arena_team_leave_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamRemove,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_remove",
        handler: handle_arena_team_remove_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamDisband,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_disband",
        handler: handle_arena_team_disband_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::ArenaTeamLeader,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_arena_team_leader",
        handler: handle_arena_team_leader_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::QueryArenaTeam,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_query_arena_team",
        handler: handle_query_arena_team_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::RequestCrowdControlSpell,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_request_crowd_control_spell",
        handler: handle_request_crowd_control_spell_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::InspectPvp,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_inspect_pvp",
        handler: handle_inspect_pvp_thunk::<S, C>,
    })?;
    Ok(())
}
