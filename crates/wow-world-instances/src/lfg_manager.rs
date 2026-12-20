// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Dungeon Finder (`LFGMgr`) queue, role-check, proposal, and kick-vote
//! state machine (Part-2 Wave P2.4 / #48).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `DungeonFinding/LFGMgr.cpp` (`JoinLfg`, `LeaveLfg`, `UpdateRoleCheck`,
//!   `UpdateProposal`, `UpdateBoot`, `GetLfgStatus`)
//! - `DungeonFinding/LFG.h` (`LfgState`, `LfgRoles`, `LfgUpdateType`, `LfgJoinResult`)

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_data::{LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp};
use wow_packet::packets::misc::LfgRideTicket;

pub const LFG_ROLE_LEADER_LIKE_CPP: u8 = 0x01;
pub const LFG_ROLE_TANK_LIKE_CPP: u8 = 0x02;
pub const LFG_ROLE_HEALER_LIKE_CPP: u8 = 0x04;
pub const LFG_ROLE_DAMAGE_LIKE_CPP: u8 = 0x08;
pub const LFG_ROLE_ANY_COMBAT_LIKE_CPP: u8 =
    LFG_ROLE_TANK_LIKE_CPP | LFG_ROLE_HEALER_LIKE_CPP | LFG_ROLE_DAMAGE_LIKE_CPP;

pub const LFG_JOIN_OK_LIKE_CPP: u8 = 0;
/// C++ `LFG_JOIN_NO_LFG_OBJECT = 0x21` (`LFGMgr.h:117`).
pub const LFG_JOIN_NO_LFG_OBJECT_LIKE_CPP: u8 = 0x21;
/// C++ `LFG_JOIN_NO_SLOTS = 0x22` (`LFGMgr.h:118`).
pub const LFG_JOIN_NO_SLOTS_LIKE_CPP: u8 = 0x22;
pub const LFG_JOIN_MEMBERS_NOT_PRESENT_LIKE_CPP: u8 = 0x25;
pub const LFG_JOIN_INVALID_SLOT_LIKE_CPP: u8 = 0x27;
pub const LFG_JOIN_DESERTER_PLAYER_LIKE_CPP: u8 = 0x28;
pub const LFG_JOIN_DESERTER_PARTY_LIKE_CPP: u8 = 0x29;
pub const LFG_JOIN_RANDOM_COOLDOWN_PLAYER_LIKE_CPP: u8 = 0x2A;
pub const LFG_JOIN_RANDOM_COOLDOWN_PARTY_LIKE_CPP: u8 = 0x2B;
pub const LFG_JOIN_CANT_USE_DUNGEONS_LIKE_CPP: u8 = 0x2D;
/// C++ `LFG_JOIN_ROLE_CHECK_FAILED = 0x2E` (`LFGMgr.h:130`).
pub const LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP: u8 = 0x2E;
pub const LFG_JOIN_NO_ROLES_LIKE_CPP: u8 = 12;

/// C++ `LFG_TIME_ROLECHECK = 45`, `LFG_TIME_PROPOSAL = 45`, `LFG_TIME_BOOT = 120` (`LFGMgr.h:55-57`).
pub const LFG_TIME_ROLECHECK_SECS_LIKE_CPP: i64 = 45;
pub const LFG_TIME_PROPOSAL_SECS_LIKE_CPP: i64 = 45;
pub const LFG_TIME_BOOT_SECS_LIKE_CPP: i64 = 120;

/// C++ `lfg::LfgUpdateType` (`LFG.h:47-71`).
pub const LFG_UPDATETYPE_ROLECHECK_ABORTED_LIKE_CPP: u8 = 4;
pub const LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP: u8 = 6;
pub const LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP: u8 = 7;
pub const LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP: u8 = 8;
pub const LFG_UPDATETYPE_PROPOSAL_FAILED_LIKE_CPP: u8 = 9;
pub const LFG_UPDATETYPE_PROPOSAL_DECLINED_LIKE_CPP: u8 = 10;
pub const LFG_UPDATETYPE_GROUP_FOUND_LIKE_CPP: u8 = 11;
pub const LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP: u8 = 13;
pub const LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP: u8 = 15;
pub const LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP: u8 = 16;
pub const LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP: u8 = 25;

/// C++ `lfg::LfgRoleCheckState` (`LFGMgr.h:142-151`).
pub const LFG_ROLECHECK_FINISHED_LIKE_CPP: u8 = 1;
pub const LFG_ROLECHECK_INITIALITING_LIKE_CPP: u8 = 2;
pub const LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP: u8 = 3;
pub const LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP: u8 = 4;
pub const LFG_ROLECHECK_ABORTED_LIKE_CPP: u8 = 5;
pub const LFG_ROLECHECK_NO_ROLE_LIKE_CPP: u8 = 6;

pub const LFG_PROPOSAL_INITIATING_LIKE_CPP: i8 = 0;
pub const LFG_PROPOSAL_FAILED_LIKE_CPP: i8 = 1;
pub const LFG_PROPOSAL_SUCCESS_LIKE_CPP: i8 = 2;

/// C++ `LfgTeleportResult` (`LFGMgr.h:97-108`).
pub const LFG_TELEPORTERROR_NONE_LIKE_CPP: u32 = 0;
pub const LFG_TELEPORTERROR_DEAD_LIKE_CPP: u32 = 1;
pub const LFG_TELEPORTERROR_FALLING_LIKE_CPP: u32 = 2;
pub const LFG_TELEPORTERROR_ON_TRANSPORT_LIKE_CPP: u32 = 3;
pub const LFG_TELEPORTERROR_EXHAUSTION_LIKE_CPP: u32 = 4;
pub const LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP: u32 = 6;
pub const LFG_TELEPORTERROR_IMMUNE_TO_SUMMONS_LIKE_CPP: u32 = 8;
/// Back-compat alias for `LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP` (`6`).
pub const LFG_TELEPORTERROR_INVALID_LOCATION_LIKE_CPP: u32 =
    LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfgStateLikeCpp {
    None,
    Rolecheck,
    Queued,
    Proposal,
    Dungeon,
    /// C++ `LFG_STATE_FINISHED_DUNGEON` (`LFG.h:81`): final boss defeated and LFG reward claimed.
    FinishedDungeon,
}

#[derive(Debug, Clone)]
pub struct LfgPlayerQueueState {
    pub ticket: LfgRideTicket,
    pub state: LfgStateLikeCpp,
    pub roles: u8,
    /// Expanded concrete compatible dungeon IDs matched in `try_form_proposal`.
    pub slots: Vec<u32>,
    /// C++ `LFGMgr::GetSelectedDungeons(guid)` (`LFGMgr.cpp:1704-1708`): original slots chosen by
    /// the player (e.g. `[262]` for Random Heroic, preserved across `is_continue` backfills).
    pub selected_dungeons: Vec<u32>,
    pub group_guid: Option<ObjectGuid>,
    pub proposal_id: Option<u32>,
    /// Party size when joining LFG (`0` for solo; `LFGMgr.cpp:1139-1141`).
    pub party_size_at_join: u8,
}

#[derive(Debug, Clone)]
pub struct LfgRoleCheckState {
    pub group_guid: ObjectGuid,
    pub leader_guid: ObjectGuid,
    pub slots: Vec<u32>,
    pub selected_dungeons: Vec<u32>,
    pub members: Vec<ObjectGuid>,
    pub roles: HashMap<ObjectGuid, u8>,
    /// Unix seconds after which `LFGMgr::Update` expires this role check (`LFGMgr.cpp:298, 557`).
    pub cancel_time_secs: i64,
}

#[derive(Debug, Clone)]
pub struct LfgProposalState {
    pub proposal_id: u32,
    pub slot: u32,
    pub state: i8,
    pub players: Vec<(ObjectGuid, u8, Option<bool>)>,
    /// Unix seconds after which `LFGMgr::Update` fails this proposal (`LFGMgr.cpp:319`).
    pub cancel_time_secs: i64,
}

#[derive(Debug, Clone)]
pub struct LfgBootVoteState {
    pub group_guid: ObjectGuid,
    pub victim_guid: ObjectGuid,
    pub votes: HashMap<ObjectGuid, bool>,
    pub total_voters: usize,
    /// Unix seconds after which `LFGMgr::Update` expires this boot vote (`LFGMgr.cpp:328, 1266`).
    pub cancel_time_secs: i64,
}

/// Active LFG dungeon run tracked for end-of-dungeon reward payouts (`LFGMgr::RewardDungeonDoneFor`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgActiveDungeonRunLikeCpp {
    pub group_guid: ObjectGuid,
    pub random_dungeon_id: u32,
    pub actual_dungeon_id: u32,
    /// `(player_guid, party_size_at_join)` for `CompletedLFGDungeonWithStrangers`.
    pub participants: Vec<(ObjectGuid, u8)>,
    /// Per-participant original selected dungeon (`LFGMgr::GetSelectedDungeons(guid)`) so mixed
    /// Random + Specific groups reward only Random/Seasonal participants (`LFGMgr.cpp:1499-1513`).
    pub participant_selected_dungeons: HashMap<ObjectGuid, u32>,
    pub rewarded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LfgJoinOutcomeLikeCpp {
    Rejected {
        result: u8,
    },
    Queued {
        ticket: LfgRideTicket,
        slots: Vec<u32>,
        roles: u8,
        matched_proposal_id: Option<u32>,
    },
    RoleCheckStarted {
        ticket: LfgRideTicket,
        group_guid: ObjectGuid,
        slots: Vec<u32>,
        members: Vec<(ObjectGuid, u8, bool)>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LfgRoleCheckOutcomeLikeCpp {
    NoActiveRoleCheck,
    Pending {
        group_guid: ObjectGuid,
        slots: Vec<u32>,
        members: Vec<(ObjectGuid, u8, bool)>,
    },
    Aborted {
        group_guid: ObjectGuid,
        leader_guid: ObjectGuid,
        slots: Vec<u32>,
        members: Vec<(ObjectGuid, u8, bool)>,
    },
    CompletedAndQueued {
        group_guid: ObjectGuid,
        slots: Vec<u32>,
        members: Vec<(ObjectGuid, u8, bool)>,
        matched_proposal_id: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LfgProposalOutcomeLikeCpp {
    NotFound,
    Updated {
        proposal_id: u32,
        slot: u32,
        state: i8,
        players: Vec<(ObjectGuid, u8, Option<bool>)>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LfgBootVoteOutcomeLikeCpp {
    NoActiveBoot,
    Recorded { yes_votes: usize, no_votes: usize, passed: Option<bool> },
}

#[derive(Debug, Default)]
pub struct LfgQueueManagerLikeCpp {
    next_ticket_id: u32,
    next_proposal_id: u32,
    next_run_group_id: u64,
    pub(crate) players: HashMap<ObjectGuid, LfgPlayerQueueState>,
    pub(crate) role_checks: HashMap<ObjectGuid, LfgRoleCheckState>,
    pub(crate) proposals: HashMap<u32, LfgProposalState>,
    pub(crate) boots: HashMap<ObjectGuid, LfgBootVoteState>,
    active_runs: HashMap<ObjectGuid, LfgActiveDungeonRunLikeCpp>,
}

impl LfgQueueManagerLikeCpp {
    fn alloc_ticket(&mut self, requester_guid: ObjectGuid, now_unix: i64) -> LfgRideTicket {
        self.next_ticket_id = self.next_ticket_id.wrapping_add(1).max(1);
        LfgRideTicket {
            requester_guid,
            id: self.next_ticket_id,
            ride_type: 1,
            time: now_unix,
            unknown925: false,
        }
    }

    #[must_use]
    pub fn get_player_state(&self, guid: ObjectGuid) -> Option<LfgPlayerQueueState> {
        self.players.get(&guid).cloned()
    }

    #[must_use]
    pub fn get_proposal(&self, proposal_id: u32) -> Option<LfgProposalState> {
        self.proposals.get(&proposal_id).cloned()
    }

    /// C++ `LFGMgr::GetSelectedDungeons(guid)` (`LFGMgr.cpp:1704-1708`).
    #[must_use]
    pub fn get_selected_dungeons_like_cpp(&self, guid: ObjectGuid) -> Vec<u32> {
        self.players.get(&guid).map_or_else(Vec::new, |st| {
            if st.selected_dungeons.is_empty() { st.slots.clone() } else { st.selected_dungeons.clone() }
        })
    }

    /// C++ `LFGMgr::GetSelectedRandomDungeon(guid)` (`LFGMgr.cpp:1710-1724`).
    #[must_use]
    pub fn get_selected_random_dungeon_like_cpp(
        &self,
        guid: ObjectGuid,
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
    ) -> Option<u32> {
        let st = self.players.get(&guid).filter(|s| s.state != LfgStateLikeCpp::None)?;
        let id = st.selected_dungeons.first().or_else(|| st.slots.first()).copied()? & 0x00FF_FFFF;
        (lfg_dungeons.get(id)?.type_id == LFG_TYPE_RANDOM_LIKE_CPP).then_some(id)
    }

    fn resolve_selected_for_join(&self, guid: ObjectGuid, fallback: &[u32], is_continue: bool) -> Vec<u32> {
        if is_continue {
            let prev = self.get_selected_dungeons_like_cpp(guid);
            if !prev.is_empty() { return prev; }
        }
        fallback.to_vec()
    }

    pub fn join_lfg(
        &mut self,
        player_guid: ObjectGuid,
        group_guid: Option<ObjectGuid>,
        group_members: &[ObjectGuid],
        roles: u8,
        slots: Vec<u32>,
        now_unix: i64,
    ) -> LfgJoinOutcomeLikeCpp {
        let selected = slots.clone();
        self.join_lfg_with_selected_dungeons_like_cpp(
            player_guid, group_guid, group_members, roles, slots, selected, false, now_unix,
        )
    }

    /// C++ `LFGMgr::JoinLfg` separating expanded matchmaking `queue_slots` from per-player
    /// `selected_dungeons` (preserving existing `selected_dungeons` when `is_continue` is true).
    #[allow(clippy::too_many_arguments)]
    pub fn join_lfg_with_selected_dungeons_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        group_guid: Option<ObjectGuid>,
        group_members: &[ObjectGuid],
        roles: u8,
        queue_slots: Vec<u32>,
        selected_dungeons: Vec<u32>,
        is_continue: bool,
        now_unix: i64,
    ) -> LfgJoinOutcomeLikeCpp {
        if queue_slots.is_empty() {
            return LfgJoinOutcomeLikeCpp::Rejected { result: LFG_JOIN_NO_SLOTS_LIKE_CPP };
        }
        if (roles & LFG_ROLE_ANY_COMBAT_LIKE_CPP) == 0 {
            return LfgJoinOutcomeLikeCpp::Rejected { result: LFG_JOIN_NO_ROLES_LIKE_CPP };
        }
        let reported_slots = if selected_dungeons.is_empty() { queue_slots.clone() } else { selected_dungeons };

        if let Some(gguid) = group_guid && group_members.len() > 1 {
            let ticket = self.alloc_ticket(gguid, now_unix);
            let mut role_map = HashMap::new();
            role_map.insert(player_guid, roles);
            let members: Vec<ObjectGuid> = group_members.to_vec();
            for &m in &members {
                let member_selected = self.resolve_selected_for_join(m, &reported_slots, is_continue);
                self.players.insert(m, LfgPlayerQueueState {
                    ticket, state: LfgStateLikeCpp::Rolecheck, roles: if m == player_guid { roles } else { 0 },
                    slots: queue_slots.clone(), selected_dungeons: member_selected,
                    group_guid: Some(gguid), proposal_id: None, party_size_at_join: members.len().min(5) as u8,
                });
            }
            let snapshot = members.iter().map(|&m| (m, role_map.get(&m).copied().unwrap_or(0), m == player_guid)).collect();
            self.role_checks.insert(gguid, LfgRoleCheckState {
                group_guid: gguid, leader_guid: player_guid, slots: queue_slots,
                selected_dungeons: reported_slots.clone(), members, roles: role_map,
                cancel_time_secs: now_unix.saturating_add(LFG_TIME_ROLECHECK_SECS_LIKE_CPP),
            });
            return LfgJoinOutcomeLikeCpp::RoleCheckStarted {
                ticket, group_guid: gguid, slots: reported_slots, members: snapshot,
            };
        }

        let ticket = self.alloc_ticket(player_guid, now_unix);
        let player_selected = self.resolve_selected_for_join(player_guid, &reported_slots, is_continue);
        self.players.insert(player_guid, LfgPlayerQueueState {
            ticket, state: LfgStateLikeCpp::Queued, roles, slots: queue_slots,
            selected_dungeons: player_selected.clone(), group_guid: None, proposal_id: None, party_size_at_join: 0,
        });
        let matched_proposal_id = self.try_form_proposal(now_unix);
        LfgJoinOutcomeLikeCpp::Queued { ticket, slots: player_selected, roles, matched_proposal_id }
    }

    pub fn leave_lfg(&mut self, requester_guid: ObjectGuid) -> Vec<ObjectGuid> {
        // Check if requester is a group GUID or a player GUID.
        if let Some(rc) = self.role_checks.remove(&requester_guid) {
            for &m in &rc.members {
                self.players.remove(&m);
            }
            return rc.members;
        }
        let group_members: Vec<ObjectGuid> = self
            .players
            .iter()
            .filter(|(_, s)| s.group_guid == Some(requester_guid))
            .map(|(g, _)| *g)
            .collect();
        if !group_members.is_empty() {
            for &m in &group_members {
                self.players.remove(&m);
            }
            return group_members;
        }
        if let Some(removed) = self.players.remove(&requester_guid) {
            if let Some(gguid) = removed.group_guid {
                self.role_checks.remove(&gguid);
                if matches!(removed.state, LfgStateLikeCpp::Queued | LfgStateLikeCpp::Rolecheck) {
                    let mut all = vec![requester_guid];
                    let peers: Vec<ObjectGuid> = self
                        .players
                        .iter()
                        .filter(|(_, s)| s.group_guid == Some(gguid))
                        .map(|(&g, _)| g)
                        .collect();
                    for peer in peers {
                        self.players.remove(&peer);
                        all.push(peer);
                    }
                    return all;
                }
            }
            return vec![requester_guid];
        }
        Vec::new()
    }

    pub fn update_role_check(
        &mut self,
        group_guid: ObjectGuid,
        player_guid: ObjectGuid,
        roles_desired: u8,
    ) -> LfgRoleCheckOutcomeLikeCpp {
        self.update_role_check_at_like_cpp(
            group_guid,
            player_guid,
            roles_desired,
            wow_world_core::session::connection_identity::unix_now(),
        )
    }

    pub fn update_role_check_at_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        player_guid: ObjectGuid,
        roles_desired: u8,
        now_unix: i64,
    ) -> LfgRoleCheckOutcomeLikeCpp {
        let Some(rc) = self.role_checks.get_mut(&group_guid) else {
            return LfgRoleCheckOutcomeLikeCpp::NoActiveRoleCheck;
        };
        if !rc.members.contains(&player_guid) {
            return LfgRoleCheckOutcomeLikeCpp::NoActiveRoleCheck;
        }
        if (roles_desired & LFG_ROLE_ANY_COMBAT_LIKE_CPP) == 0 {
            let rc = self.role_checks.remove(&group_guid).expect("present");
            for &m in &rc.members {
                self.players.remove(&m);
            }
            let members = rc
                .members
                .iter()
                .map(|&m| (m, rc.roles.get(&m).copied().unwrap_or(0), rc.roles.contains_key(&m)))
                .collect();
            return LfgRoleCheckOutcomeLikeCpp::Aborted {
                group_guid,
                leader_guid: rc.leader_guid,
                slots: if rc.selected_dungeons.is_empty() { rc.slots } else { rc.selected_dungeons },
                members,
            };
        }
        rc.roles.insert(player_guid, roles_desired);
        if let Some(p) = self.players.get_mut(&player_guid) {
            p.roles = roles_desired;
        }
        let all_responded = rc.members.iter().all(|m| rc.roles.contains_key(m));
        let members: Vec<(ObjectGuid, u8, bool)> = rc
            .members
            .iter()
            .map(|&m| (m, rc.roles.get(&m).copied().unwrap_or(0), rc.roles.contains_key(&m)))
            .collect();
        let slots = if rc.selected_dungeons.is_empty() { rc.slots.clone() } else { rc.selected_dungeons.clone() };
        if all_responded {
            let rc = self.role_checks.remove(&group_guid).expect("present");
            for &m in &rc.members {
                if let Some(p) = self.players.get_mut(&m) {
                    p.state = LfgStateLikeCpp::Queued;
                }
            }
            let matched_proposal_id = self.try_form_proposal(now_unix);
            LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued {
                group_guid,
                slots,
                members,
                matched_proposal_id,
            }
        } else {
            LfgRoleCheckOutcomeLikeCpp::Pending {
                group_guid,
                slots,
                members,
            }
        }
    }

    pub fn update_proposal(
        &mut self,
        proposal_id: u32,
        player_guid: ObjectGuid,
        accepted: bool,
    ) -> LfgProposalOutcomeLikeCpp {
        let Some(prop) = self.proposals.get_mut(&proposal_id) else {
            return LfgProposalOutcomeLikeCpp::NotFound;
        };
        let Some(entry) = prop.players.iter_mut().find(|(g, _, _)| *g == player_guid) else {
            return LfgProposalOutcomeLikeCpp::NotFound;
        };
        entry.2 = Some(accepted);
        if !accepted {
            prop.state = LFG_PROPOSAL_FAILED_LIKE_CPP;
            let snapshot = prop.clone();
            self.proposals.remove(&proposal_id);
            let decliner_group = self.players.get(&player_guid).and_then(|p| p.group_guid);
            for (g, _, resp) in &snapshot.players {
                let in_decliner_group = decliner_group
                    .is_some_and(|gg| self.players.get(g).and_then(|p| p.group_guid) == Some(gg));
                if *g == player_guid || *resp == Some(false) || in_decliner_group {
                    self.players.remove(g);
                } else if let Some(p) = self.players.get_mut(g) {
                    p.state = LfgStateLikeCpp::Queued;
                    p.proposal_id = None;
                }
            }
            return LfgProposalOutcomeLikeCpp::Updated {
                proposal_id,
                slot: snapshot.slot,
                state: snapshot.state,
                players: snapshot.players,
            };
        }
        let all_accepted = prop.players.iter().all(|(_, _, r)| *r == Some(true));
        if all_accepted {
            prop.state = LFG_PROPOSAL_SUCCESS_LIKE_CPP;
            let snapshot = prop.clone();
            self.proposals.remove(&proposal_id);
            for (g, _, _) in &snapshot.players {
                if let Some(p) = self.players.get_mut(g) {
                    p.state = LfgStateLikeCpp::Dungeon;
                    p.proposal_id = None;
                }
            }
            return LfgProposalOutcomeLikeCpp::Updated {
                proposal_id,
                slot: snapshot.slot,
                state: snapshot.state,
                players: snapshot.players,
            };
        }
        LfgProposalOutcomeLikeCpp::Updated {
            proposal_id,
            slot: prop.slot,
            state: prop.state,
            players: prop.players.clone(),
        }
    }

    pub fn start_boot_vote(
        &mut self,
        group_guid: ObjectGuid,
        victim_guid: ObjectGuid,
        initiator_guid: ObjectGuid,
        total_voters: usize,
    ) {
        self.start_boot_vote_at_like_cpp(
            group_guid,
            victim_guid,
            initiator_guid,
            total_voters,
            wow_world_core::session::connection_identity::unix_now(),
        );
    }

    pub fn start_boot_vote_at_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        victim_guid: ObjectGuid,
        initiator_guid: ObjectGuid,
        total_voters: usize,
        now_unix: i64,
    ) {
        let mut votes = HashMap::new();
        votes.insert(initiator_guid, true);
        self.boots.insert(
            group_guid,
            LfgBootVoteState {
                group_guid,
                victim_guid,
                votes,
                total_voters: total_voters.max(1),
                cancel_time_secs: now_unix.saturating_add(LFG_TIME_BOOT_SECS_LIKE_CPP),
            },
        );
    }

    pub fn update_boot(&mut self, player_guid: ObjectGuid, agree: bool) -> LfgBootVoteOutcomeLikeCpp {
        let Some(group_guid) = self
            .players
            .get(&player_guid)
            .and_then(|p| p.group_guid)
            .or_else(|| {
                self.boots
                    .keys()
                    .next()
                    .copied()
            })
        else {
            return LfgBootVoteOutcomeLikeCpp::NoActiveBoot;
        };
        let Some(boot) = self.boots.get_mut(&group_guid) else {
            return LfgBootVoteOutcomeLikeCpp::NoActiveBoot;
        };
        if boot.victim_guid == player_guid {
            return LfgBootVoteOutcomeLikeCpp::NoActiveBoot;
        }
        boot.votes.insert(player_guid, agree);
        let yes_votes = boot.votes.values().filter(|&&v| v).count();
        let no_votes = boot.votes.values().filter(|&&v| !v).count();
        let needed = (boot.total_voters / 2) + 1;
        let passed = if yes_votes >= needed {
            Some(true)
        } else if no_votes >= needed || boot.votes.len() >= boot.total_voters {
            Some(false)
        } else {
            None
        };
        if passed.is_some() {
            self.boots.remove(&group_guid);
        }
        LfgBootVoteOutcomeLikeCpp::Recorded {
            yes_votes,
            no_votes,
            passed,
        }
    }

    /// Try to match 5 queued players (1 Tank, 1 Healer, 3 Damage) sharing a common dungeon slot.
    fn try_form_proposal(&mut self, now_unix: i64) -> Option<u32> {
        let mut by_slot: HashMap<u32, Vec<(ObjectGuid, u8)>> = HashMap::new();
        for (&guid, st) in &self.players {
            if st.state == LfgStateLikeCpp::Queued && st.proposal_id.is_none() {
                for &slot in &st.slots {
                    by_slot.entry(slot).or_default().push((guid, st.roles));
                }
            }
        }
        for (slot, candidates) in by_slot {
            if candidates.len() < 5 {
                continue;
            }
            let mut used = HashSet::new();
            let tank = candidates
                .iter()
                .find(|(g, r)| (r & LFG_ROLE_TANK_LIKE_CPP) != 0 && used.insert(*g))
                .map(|(g, _)| (*g, LFG_ROLE_TANK_LIKE_CPP));
            let healer = candidates
                .iter()
                .find(|(g, r)| (r & LFG_ROLE_HEALER_LIKE_CPP) != 0 && used.insert(*g))
                .map(|(g, _)| (*g, LFG_ROLE_HEALER_LIKE_CPP));
            let mut dps = Vec::new();
            for (g, r) in &candidates {
                if dps.len() < 3 && (r & LFG_ROLE_DAMAGE_LIKE_CPP) != 0 && used.insert(*g) {
                    dps.push((*g, LFG_ROLE_DAMAGE_LIKE_CPP));
                }
            }
            if let (Some(t), Some(h)) = (tank, healer)
                && dps.len() == 3
            {
                self.next_proposal_id = self.next_proposal_id.wrapping_add(1).max(1);
                let proposal_id = self.next_proposal_id;
                let mut players = Vec::with_capacity(5);
                players.push((t.0, t.1, None));
                players.push((h.0, h.1, None));
                for (g, r) in dps {
                    players.push((g, r, None));
                }
                for (g, _, _) in &players {
                    if let Some(p) = self.players.get_mut(g) {
                        p.state = LfgStateLikeCpp::Proposal;
                        p.proposal_id = Some(proposal_id);
                    }
                }
                self.proposals.insert(
                    proposal_id,
                    LfgProposalState {
                        proposal_id,
                        slot,
                        state: LFG_PROPOSAL_INITIATING_LIKE_CPP,
                        players,
                        cancel_time_secs: now_unix.saturating_add(LFG_TIME_PROPOSAL_SECS_LIKE_CPP),
                    },
                );
                return Some(proposal_id);
            }
        }
        None
    }

    fn alloc_run_group_guid(&mut self) -> ObjectGuid {
        self.next_run_group_id = self.next_run_group_id.wrapping_add(1).max(1);
        ObjectGuid::create_group(0x4000_0000_u64.wrapping_add(self.next_run_group_id))
    }

    /// Resolve an accepted LFG proposal (`LFG_PROPOSAL_SUCCESS`) into an active dungeon run via
    /// [`Self::start_dungeon_run_like_cpp`], choosing a uniform random candidate for random queues
    /// (`LFGQueue::CheckCompatibility`, `LFGQueue.cpp:545`).
    pub fn start_run_for_accepted_proposal_like_cpp(
        &mut self,
        slot: u32,
        players: &[(ObjectGuid, u8, Option<bool>)],
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
    ) -> Option<ObjectGuid> {
        self.start_run_for_accepted_proposal_with_picker_like_cpp(
            slot,
            players,
            lfg_dungeons,
            |len| rand::Rng::gen_range(&mut rand::thread_rng(), 0..len),
        )
    }

    /// Deterministic-picker variant of [`Self::start_run_for_accepted_proposal_like_cpp`].
    /// Returns `None` if `players` is empty, `slot & 0x00FF_FFFF` is missing from `lfg_dungeons`,
    /// or a random dungeon has no candidate dungeons.
    pub fn start_run_for_accepted_proposal_with_picker_like_cpp<F>(
        &mut self,
        slot: u32,
        players: &[(ObjectGuid, u8, Option<bool>)],
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
        pick_index: F,
    ) -> Option<ObjectGuid>
    where
        F: FnOnce(usize) -> usize,
    {
        if players.is_empty() {
            return None;
        }
        let queued_id = slot & 0x00FF_FFFF;
        let entry = lfg_dungeons.get(queued_id)?;
        let (random_dungeon_id, actual_dungeon_id) = if entry.type_id == LFG_TYPE_RANDOM_LIKE_CPP {
            if entry.group == 0 {
                return None;
            }
            let candidates = lfg_dungeons.dungeons_by_random_like_cpp(queued_id);
            if candidates.is_empty() {
                return None;
            }
            let idx = pick_index(candidates.len()) % candidates.len();
            let actual = *candidates.iter().nth(idx)?;
            (queued_id, actual)
        } else {
            (queued_id, queued_id)
        };
        let first_group = players
            .first()
            .and_then(|(g, _, _)| self.players.get(g).and_then(|p| p.group_guid));
        let group_guid = match first_group {
            Some(gg)
                if players
                    .iter()
                    .all(|(g, _, _)| self.players.get(g).and_then(|p| p.group_guid) == Some(gg)) =>
            {
                gg
            }
            _ => self.alloc_run_group_guid(),
        };
        let participants: Vec<(ObjectGuid, u8)> = players
            .iter()
            .map(|(g, _, _)| (*g, self.players.get(g).map_or(0, |p| p.party_size_at_join)))
            .collect();
        let participant_selected_dungeons: HashMap<ObjectGuid, u32> = players
            .iter()
            .map(|(g, _, _)| {
                let sel = self
                    .get_selected_dungeons_like_cpp(*g)
                    .first()
                    .copied()
                    .map_or(random_dungeon_id, |s| s & 0x00FF_FFFF);
                (*g, sel)
            })
            .collect();
        for (g, _, _) in players {
            if let Some(p) = self.players.get_mut(g) {
                p.group_guid = Some(group_guid);
            }
        }
        self.active_runs.insert(
            group_guid,
            LfgActiveDungeonRunLikeCpp {
                group_guid,
                random_dungeon_id,
                actual_dungeon_id,
                participants,
                participant_selected_dungeons,
                rewarded: false,
            },
        );
        Some(group_guid)
    }

    /// Look up the `group_guid` of an active (unrewarded) LFG run containing `player_guid`.
    #[must_use]
    pub fn active_run_group_guid_for_player_like_cpp(
        &self,
        player_guid: ObjectGuid,
    ) -> Option<ObjectGuid> {
        self.active_runs.values().find_map(|run| {
            (!run.rewarded && run.participants.iter().any(|&(g, _)| g == player_guid))
                .then_some(run.group_guid)
        })
    }

    /// Register an active LFG dungeon run for `group_guid` so `RewardDungeonDoneFor`
    /// knows the random dungeon queue entry, concrete dungeon ID, and join party sizes.
    pub fn start_dungeon_run_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        random_dungeon_id: u32,
        actual_dungeon_id: u32,
        participants: Vec<(ObjectGuid, u8)>,
    ) {
        self.active_runs.insert(
            group_guid,
            LfgActiveDungeonRunLikeCpp {
                group_guid,
                random_dungeon_id,
                actual_dungeon_id,
                participants,
                participant_selected_dungeons: HashMap::new(),
                rewarded: false,
            },
        );
    }

    #[must_use]
    pub fn active_dungeon_run_like_cpp(
        &self,
        group_guid: ObjectGuid,
    ) -> Option<&LfgActiveDungeonRunLikeCpp> {
        self.active_runs.get(&group_guid)
    }

    /// Atomically claim the end-of-dungeon reward once per LFG run (`LFG_STATE_FINISHED_DUNGEON`).
    pub fn claim_dungeon_run_reward_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
    ) -> Option<LfgActiveDungeonRunLikeCpp> {
        let run = self.active_runs.get_mut(&group_guid)?;
        if run.rewarded {
            return None;
        }
        run.rewarded = true;
        let snapshot = run.clone();
        for &(player_guid, _) in &snapshot.participants {
            if let Some(player_state) = self.players.get_mut(&player_guid) {
                player_state.state = LfgStateLikeCpp::FinishedDungeon;
            }
        }
        Some(snapshot)
    }

    pub fn clear_dungeon_run_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
    ) -> Option<LfgActiveDungeonRunLikeCpp> {
        self.active_runs.remove(&group_guid)
    }
}

pub(crate) static GLOBAL_LFG_MANAGER: LazyLock<Mutex<LfgQueueManagerLikeCpp>> =
    LazyLock::new(|| Mutex::new(LfgQueueManagerLikeCpp::default()));

#[cfg(test)]
#[path = "../unit_tests/lfg_manager_tests.rs"]
mod tests;
