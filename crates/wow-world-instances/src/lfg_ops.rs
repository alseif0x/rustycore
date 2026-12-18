// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dungeon Finder & LFG List client handler bodies (`LFGHandler.cpp`, Part-2 Wave P2.4 / #48).

use tracing::warn;
use wow_core::ObjectGuid;
use wow_packet::packets::lfg::{
    LfgJoinResult, LfgListApplyToGroupResult, LfgListSearchResults, LfgProposalUpdate,
    LfgProposalUpdatePlayer, LfgQueueStatus, LfgRoleCheckUpdate, LfgRoleCheckUpdateMember,
    LfgTeleportDenied,
};
use wow_packet::packets::misc::{
    DfBootPlayerVote, DfJoin, DfLeave, DfProposalResponse, DfSetRoles, DfTeleport,
    LFG_QUEUE_DUNGEON_LIKE_CPP, LFG_UPDATE_TYPE_REMOVED_FROM_QUEUE_LIKE_CPP, LfgRideTicket,
    LfgUpdateStatus,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::dungeon_finding_handlers::DungeonFindingHandlerCxLikeCpp;
use crate::lfg_manager::{
    GLOBAL_LFG_MANAGER, LFG_JOIN_OK_LIKE_CPP, LFG_PROPOSAL_SUCCESS_LIKE_CPP,
    LFG_ROLECHECK_ABORTED_LIKE_CPP,
    LFG_ROLECHECK_FINISHED_LIKE_CPP, LFG_ROLECHECK_INITIALITING_LIKE_CPP,
    LFG_TELEPORTERROR_INVALID_LOCATION_LIKE_CPP, LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP,
    LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP, LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP,
    LfgJoinOutcomeLikeCpp, LfgProposalOutcomeLikeCpp, LfgRoleCheckOutcomeLikeCpp, LfgStateLikeCpp,
};

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl<'a> DungeonFindingHandlerCxLikeCpp<'a> {
    fn group_context_for_player(&self, _player_guid: ObjectGuid) -> (Option<ObjectGuid>, Vec<ObjectGuid>) {
        let Some((group_guid, members)) = self
            .hub
            .shared()
            .core
            .player_group_owner_access_like_cpp()
            .party_group_for_values_update_like_cpp()
        else {
            return (None, Vec::new());
        };
        let gguid = ObjectGuid::new(
            (wow_core::guid::HighGuid::Party as i64) << 58,
            group_guid as i64,
        );
        (Some(gguid), members)
    }

    /// `CMSG_DF_JOIN` (`0x360B`, `LFGHandler.cpp:20-55`).
    pub async fn handle_df_join(&mut self, mut pkt: WorldPacket) {
        let req = match DfJoin::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfJoin parse failed: {error}"
                );
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let (group_guid, group_members) = if req.queue_as_group {
            self.group_context_for_player(player_guid)
        } else {
            (None, Vec::new())
        };
        // C++ `LFGHandler.cpp:47`: strip `(type << 24)` tag byte before inserting into queue.
        let masked_slots: Vec<u32> = req.slots.iter().map(|slot| slot & 0x00FF_FFFF).collect();
        let now = now_unix_secs();
        let outcome = {
            let mut mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            mgr.join_lfg(
                player_guid,
                group_guid,
                &group_members,
                req.roles,
                masked_slots,
                now,
            )
        };
        match outcome {
            LfgJoinOutcomeLikeCpp::Rejected { result } => {
                self.publication_like_cpp().send_packet_realm(&LfgJoinResult {
                    ticket: LfgRideTicket {
                        requester_guid: player_guid,
                        id: 0,
                        ride_type: 1,
                        time: now,
                        unknown925: false,
                    },
                    result,
                    result_detail: 0,
                    black_list: Vec::new(),
                    black_list_names: Vec::new(),
                });
            }
            LfgJoinOutcomeLikeCpp::Queued {
                ticket,
                slots,
                roles,
                ..
            } => {
                self.publication_like_cpp().send_packet_realm(&LfgJoinResult {
                    ticket,
                    result: LFG_JOIN_OK_LIKE_CPP,
                    result_detail: 0,
                    black_list: Vec::new(),
                    black_list_names: Vec::new(),
                });
                self.publication_like_cpp().send_packet_realm(&LfgUpdateStatus {
                    ticket,
                    sub_type: LFG_QUEUE_DUNGEON_LIKE_CPP,
                    reason: LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP,
                    slots: slots.clone(),
                    requested_roles: roles,
                    suspended_players: Vec::new(),
                    queue_map_id: 0,
                    notify_ui: true,
                    is_party: false,
                    joined: true,
                    lfg_joined: true,
                    queued: true,
                    unused: false,
                });
                if let Some(&first_slot) = slots.first() {
                    self.publication_like_cpp().send_packet_realm(&LfgQueueStatus {
                        ticket,
                        slot: first_slot,
                        avg_wait_time_me: u32::MAX,
                        avg_wait_time: u32::MAX,
                        avg_wait_time_by_role: [u32::MAX; 3],
                        last_needed: [1, 1, 3],
                        queued_time: 0,
                    });
                }
            }
            LfgJoinOutcomeLikeCpp::RoleCheckStarted {
                slots, members, ..
            } => {
                self.publication_like_cpp()
                    .send_packet_realm(&LfgRoleCheckUpdate {
                        party_index: req.party_index.unwrap_or(0),
                        role_check_status: LFG_ROLECHECK_INITIALITING_LIKE_CPP,
                        join_slots: slots,
                        bg_queue_ids: Vec::new(),
                        group_finder_activity_id: 0,
                        is_beginning: true,
                        is_requeue: false,
                        members: members
                            .into_iter()
                            .map(|(guid, roles_desired, complete)| LfgRoleCheckUpdateMember {
                                guid,
                                roles_desired,
                                level: 80,
                                role_check_complete: complete,
                            })
                            .collect(),
                    });
            }
        }
    }

    /// `CMSG_DF_LEAVE` (`0x3614`, `LFGHandler.cpp:57-67`).
    pub async fn handle_df_leave(&mut self, mut pkt: WorldPacket) {
        let req = match DfLeave::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfLeave parse failed: {error}"
                );
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let target = if req.ticket.requester_guid.is_empty() {
            player_guid
        } else {
            req.ticket.requester_guid
        };
        let removed = {
            let mut mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            mgr.leave_lfg(target)
        };
        if !removed.is_empty() {
            self.publication_like_cpp()
                .send_packet_realm(&LfgUpdateStatus::removed_from_queue());
        }
    }

    /// `CMSG_DF_PROPOSAL_RESPONSE` (`0x3609`, `LFGHandler.cpp:69-74`).
    pub async fn handle_df_proposal_response(&mut self, mut pkt: WorldPacket) {
        let req = match DfProposalResponse::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfProposalResponse parse failed: {error}"
                );
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let outcome = {
            let mut mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let outcome = mgr.update_proposal(req.proposal_id, player_guid, req.accepted);
            if let LfgProposalOutcomeLikeCpp::Updated {
                slot,
                state,
                ref players,
                ..
            } = outcome
                && state == LFG_PROPOSAL_SUCCESS_LIKE_CPP
                && let Some(lfg_dungeons) = self.lfg_dungeons
            {
                let _ = mgr.start_run_for_accepted_proposal_like_cpp(slot, players, lfg_dungeons);
            }
            outcome
        };
        if let LfgProposalOutcomeLikeCpp::Updated {
            proposal_id,
            slot,
            state,
            players,
        } = outcome
        {
            self.publication_like_cpp()
                .send_packet_realm(&LfgProposalUpdate {
                    ticket: req.ticket,
                    instance_id: req.instance_id,
                    proposal_id,
                    slot,
                    state,
                    completed_mask: 0,
                    encounter_mask: 0,
                    unused: 0,
                    valid_completed_mask: false,
                    proposal_silent: false,
                    is_requeue: false,
                    players: players
                        .into_iter()
                        .map(|(g, roles, resp)| LfgProposalUpdatePlayer {
                            roles,
                            me: g == player_guid,
                            same_party: false,
                            my_party: g == player_guid,
                            responded: resp.is_some(),
                            accepted: resp.unwrap_or(false),
                        })
                        .collect(),
                });
        }
    }

    /// `CMSG_DF_SET_ROLES` (`0x3617`, `LFGHandler.cpp:76-90`).
    pub async fn handle_df_set_roles(&mut self, mut pkt: WorldPacket) {
        let req = match DfSetRoles::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfSetRoles parse failed: {error}"
                );
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let (Some(group_guid), _) = self.group_context_for_player(player_guid) else {
            return;
        };
        let outcome = {
            let mut mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            mgr.update_role_check(group_guid, player_guid, req.roles_desired)
        };
        let (status, slots, members) = match outcome {
            LfgRoleCheckOutcomeLikeCpp::NoActiveRoleCheck => return,
            LfgRoleCheckOutcomeLikeCpp::Pending { slots, members, .. } => {
                (LFG_ROLECHECK_INITIALITING_LIKE_CPP, slots, members)
            }
            LfgRoleCheckOutcomeLikeCpp::Aborted { slots, members, .. } => {
                (LFG_ROLECHECK_ABORTED_LIKE_CPP, slots, members)
            }
            LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued { slots, members, .. } => {
                (LFG_ROLECHECK_FINISHED_LIKE_CPP, slots, members)
            }
        };
        self.publication_like_cpp()
            .send_packet_realm(&LfgRoleCheckUpdate {
                party_index: req.party_index.unwrap_or(0),
                role_check_status: status,
                join_slots: slots,
                bg_queue_ids: Vec::new(),
                group_finder_activity_id: 0,
                is_beginning: false,
                is_requeue: false,
                members: members
                    .into_iter()
                    .map(|(guid, roles_desired, complete)| LfgRoleCheckUpdateMember {
                        guid,
                        roles_desired,
                        level: 80,
                        role_check_complete: complete,
                    })
                    .collect(),
            });
    }

    /// `CMSG_DF_BOOT_PLAYER_VOTE` (`0x3618`, `LFGHandler.cpp:92-98`).
    pub async fn handle_df_boot_player_vote(&mut self, mut pkt: WorldPacket) {
        let req = match DfBootPlayerVote::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfBootPlayerVote parse failed: {error}"
                );
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let mut mgr = GLOBAL_LFG_MANAGER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _ = mgr.update_boot(player_guid, req.vote);
    }

    /// `CMSG_DF_TELEPORT` (`0x3619`, `LFGHandler.cpp:100-105`).
    pub async fn handle_df_teleport(&mut self, mut pkt: WorldPacket) {
        let req = match DfTeleport::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfTeleport parse failed: {error}"
                );
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let in_lfg_dungeon = {
            let mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            mgr.get_player_state(player_guid)
                .is_some_and(|s| s.state == LfgStateLikeCpp::Dungeon)
        };
        if !in_lfg_dungeon {
            let _ = req.teleport_out;
            self.publication_like_cpp()
                .send_packet_realm(&LfgTeleportDenied {
                    reason: LFG_TELEPORTERROR_INVALID_LOCATION_LIKE_CPP,
                });
        }
    }

    /// `CMSG_LFG_LIST_SEARCH` (`0x360E`, `LFGHandler.cpp:584-594`).
    pub async fn handle_lfg_list_search(&mut self, _pkt: WorldPacket) {
        if self.hub.shared().core.player_guid().is_none() {
            return;
        }
        self.publication_like_cpp()
            .send_packet_realm(&LfgListSearchResults { result_count: 0 });
    }

    /// `CMSG_LFG_LIST_LEAVE` (`0x360C`, `LFGHandler.cpp:596-619`).
    pub async fn handle_lfg_list_leave(&mut self, _pkt: WorldPacket) {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let removed = {
            let mut mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            mgr.leave_lfg(player_guid)
        };
        if !removed.is_empty() {
            let is_party = self.group_context_for_player(player_guid).0.is_some();
            self.publication_like_cpp().send_packet_realm(&LfgUpdateStatus {
                ticket: LfgRideTicket::default(),
                sub_type: LFG_QUEUE_DUNGEON_LIKE_CPP,
                reason: LFG_UPDATE_TYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
                slots: Vec::new(),
                requested_roles: 0,
                suspended_players: Vec::new(),
                queue_map_id: 0,
                notify_ui: true,
                is_party,
                joined: false,
                lfg_joined: false,
                queued: false,
                unused: false,
            });
        }
    }

    /// `CMSG_LFG_LIST_APPLY_TO_GROUP` (`0x360F`, `LFGHandler.cpp:621-632`).
    pub async fn handle_lfg_list_apply_to_group(&mut self, _pkt: WorldPacket) {
        if self.hub.shared().core.player_guid().is_none() {
            return;
        }
        self.publication_like_cpp()
            .send_packet_realm(&LfgListApplyToGroupResult {
                result: 1,
                application_id: 0,
            });
    }

    /// Shared status response helper for `CMSG_DF_GET_JOIN_STATUS` and `CMSG_LFG_LIST_GET_STATUS`.
    pub(crate) fn send_live_lfg_status_if_active_like_cpp(&self, send_empty_when_none: bool) {
        let state = self.hub.shared().core.player_guid().and_then(|guid| {
            let mgr = GLOBAL_LFG_MANAGER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            mgr.get_player_state(guid)
        });
        if let Some(st) = state {
            let is_party = st.group_guid.is_some();
            let joined = st.state != LfgStateLikeCpp::None;
            let queued = st.state == LfgStateLikeCpp::Queued;
            let reason = if queued {
                LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP
            } else {
                LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP
            };
            self.publication_like_cpp().send_packet_realm(&LfgUpdateStatus {
                ticket: st.ticket,
                sub_type: LFG_QUEUE_DUNGEON_LIKE_CPP,
                reason,
                slots: st.slots,
                requested_roles: st.roles,
                suspended_players: Vec::new(),
                queue_map_id: 0,
                notify_ui: true,
                is_party,
                joined,
                lfg_joined: joined,
                queued,
                unused: false,
            });
        } else if send_empty_when_none {
            self.publication_like_cpp()
                .send_packet_realm(&LfgUpdateStatus::removed_from_queue());
        }
    }
}
