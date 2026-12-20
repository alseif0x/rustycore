// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Periodic `LFGMgr::Update` timeout expiry for role checks (`LFG_TIME_ROLECHECK = 45s`),
//! proposals (`LFG_TIME_PROPOSAL = 45s`), and vote-kicks (`LFG_TIME_BOOT = 120s`)
//! (`LFGMgr.cpp:286-340, 1160-1231`, `L27` / `#48`).
//!
//! **Lock discipline:** `tick_global_lfg_timeouts_like_cpp` acquires `GLOBAL_LFG_MANAGER` only
//! to collect & mutate expired entries, drops the mutex, and encodes all `CONNECTION_TYPE_REALM`
//! packets strictly outside every lock.

use std::collections::{HashMap, HashSet};

use wow_core::ObjectGuid;
use wow_data::LfgDungeonStoreLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::lfg::{LfgJoinResult, LfgRoleCheckUpdate, LfgRoleCheckUpdateMember};

use crate::lfg_fanout::{
    LfgParticipantWireContextLikeCpp, build_lfg_proposal_update_for_recipient_like_cpp,
    build_lfg_update_status_like_cpp, snapshot_participants_like_cpp,
    wire_slot_for_dungeon_like_cpp,
};
use crate::lfg_manager::{
    GLOBAL_LFG_MANAGER, LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP, LFG_PROPOSAL_FAILED_LIKE_CPP,
    LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP, LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP,
    LFG_UPDATETYPE_PROPOSAL_FAILED_LIKE_CPP, LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
    LfgQueueManagerLikeCpp, LfgStateLikeCpp,
};

/// One pre-serialized `CONNECTION_TYPE_REALM` packet produced by LFG timeout expiry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgTimeoutDeliveryLikeCpp {
    pub recipient_guid: ObjectGuid,
    pub packet_bytes: Vec<u8>,
}

struct ExpiredRoleCheckLikeCpp {
    leader_guid: ObjectGuid,
    slots: Vec<u32>,
    members: Vec<(ObjectGuid, u8, bool)>,
    contexts: HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
}

struct ExpiredProposalLikeCpp {
    proposal_id: u32,
    slot: u32,
    players: Vec<(ObjectGuid, u8, Option<bool>)>,
    removed_groups: HashSet<ObjectGuid>,
    contexts: HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
}

struct DrainedLfgTimeoutsLikeCpp {
    role_checks: Vec<ExpiredRoleCheckLikeCpp>,
    proposals: Vec<ExpiredProposalLikeCpp>,
}

fn drain_expired_lfg_timeouts_locked_like_cpp(
    mgr: &mut LfgQueueManagerLikeCpp,
    now_secs: i64,
) -> DrainedLfgTimeoutsLikeCpp {
    if mgr.role_checks.is_empty() && mgr.proposals.is_empty() && mgr.boots.is_empty() {
        return DrainedLfgTimeoutsLikeCpp {
            role_checks: Vec::new(),
            proposals: Vec::new(),
        };
    }

    // 1. Expired role checks (`LFGMgr.cpp:294-313`: `currTime >= roleCheck.cancelTime`).
    let expired_rc_keys: Vec<ObjectGuid> = mgr
        .role_checks
        .iter()
        .filter(|(_, rc)| now_secs >= rc.cancel_time_secs)
        .map(|(&gguid, _)| gguid)
        .collect();
    let mut role_checks = Vec::with_capacity(expired_rc_keys.len());
    for gguid in expired_rc_keys {
        if let Some(rc) = mgr.role_checks.remove(&gguid) {
            let contexts = snapshot_participants_like_cpp(mgr, rc.members.iter().copied());
            let members = rc
                .members
                .iter()
                .map(|&m| {
                    (
                        m,
                        rc.roles.get(&m).copied().unwrap_or(0),
                        rc.roles.contains_key(&m),
                    )
                })
                .collect();
            for &m in &rc.members {
                mgr.players.remove(&m);
            }
            let slots = if rc.selected_dungeons.is_empty() {
                rc.slots
            } else {
                rc.selected_dungeons
            };
            role_checks.push(ExpiredRoleCheckLikeCpp {
                leader_guid: rc.leader_guid,
                slots,
                members,
                contexts,
            });
        }
    }

    // 2. Expired proposals (`LFGMgr.cpp:316-321, 1160-1231`: `proposal.cancelTime < currTime`).
    let expired_prop_ids: Vec<u32> = mgr
        .proposals
        .iter()
        .filter(|(_, prop)| prop.cancel_time_secs < now_secs)
        .map(|(&pid, _)| pid)
        .collect();
    let mut proposals = Vec::with_capacity(expired_prop_ids.len());
    for pid in expired_prop_ids {
        if let Some(mut prop) = mgr.proposals.remove(&pid) {
            let contexts =
                snapshot_participants_like_cpp(mgr, prop.players.iter().map(|&(g, _, _)| g));
            // Mark every pending player as denied (`LFGMgr.cpp:1167-1170`).
            for (_, _, resp) in &mut prop.players {
                if resp.is_none() {
                    *resp = Some(false);
                }
            }
            // Collect party groups of players who did not accept (`LFGMgr.cpp:1174-1186`).
            let mut removed_groups = HashSet::new();
            for &(guid, _, resp) in &prop.players {
                if resp == Some(false)
                    && let Some(gg) = contexts.get(&guid).and_then(|c| c.group_guid)
                {
                    removed_groups.insert(gg);
                }
            }
            for &(guid, _, resp) in &prop.players {
                let in_removed_party = contexts
                    .get(&guid)
                    .and_then(|c| c.group_guid)
                    .is_some_and(|gg| removed_groups.contains(&gg));
                if resp == Some(false) || in_removed_party {
                    mgr.players.remove(&guid);
                } else if let Some(st) = mgr.players.get_mut(&guid) {
                    st.state = LfgStateLikeCpp::Queued;
                    st.proposal_id = None;
                }
            }
            proposals.push(ExpiredProposalLikeCpp {
                proposal_id: prop.proposal_id,
                slot: prop.slot,
                players: prop.players,
                removed_groups,
                contexts,
            });
        }
    }

    // 3. Expired boot votes (`LFGMgr.cpp:324-340`: `boot.cancelTime < currTime`).
    mgr.boots.retain(|_, boot| boot.cancel_time_secs >= now_secs);

    DrainedLfgTimeoutsLikeCpp {
        role_checks,
        proposals,
    }
}

fn encode_drained_lfg_timeouts_like_cpp(
    drained: DrainedLfgTimeoutsLikeCpp,
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
) -> Vec<LfgTimeoutDeliveryLikeCpp> {
    let mut out = Vec::new();
    for rc in drained.role_checks {
        let wire_slots: Vec<u32> = rc
            .slots
            .iter()
            .map(|&s| wire_slot_for_dungeon_like_cpp(lfg_dungeons, s))
            .collect();
        let rc_bytes = LfgRoleCheckUpdate {
            party_index: 127,
            role_check_status: LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP,
            join_slots: wire_slots,
            bg_queue_ids: Vec::new(),
            group_finder_activity_id: 0,
            is_beginning: false,
            is_requeue: false,
            members: rc
                .members
                .iter()
                .map(|&(guid, roles_desired, complete)| LfgRoleCheckUpdateMember {
                    guid,
                    roles_desired,
                    level: 80,
                    role_check_complete: complete,
                })
                .collect(),
        }
        .to_bytes();
        for &(guid, _, _) in &rc.members {
            out.push(LfgTimeoutDeliveryLikeCpp {
                recipient_guid: guid,
                packet_bytes: rc_bytes.clone(),
            });
            if guid == rc.leader_guid {
                let ticket = rc
                    .contexts
                    .get(&guid)
                    .map(|c| c.ticket)
                    .unwrap_or_default();
                let join_bytes = LfgJoinResult {
                    ticket,
                    result: LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP,
                    result_detail: LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP,
                    black_list: Vec::new(),
                    black_list_names: Vec::new(),
                }
                .to_bytes();
                out.push(LfgTimeoutDeliveryLikeCpp {
                    recipient_guid: guid,
                    packet_bytes: join_bytes,
                });
            }
        }
    }

    for prop in drained.proposals {
        for &(guid, roles, resp) in &prop.players {
            let prop_bytes = build_lfg_proposal_update_for_recipient_like_cpp(
                lfg_dungeons,
                guid,
                prop.proposal_id,
                prop.slot,
                LFG_PROPOSAL_FAILED_LIKE_CPP,
                &prop.players,
                &prop.contexts,
                None,
                0,
            )
            .to_bytes();
            out.push(LfgTimeoutDeliveryLikeCpp {
                recipient_guid: guid,
                packet_bytes: prop_bytes,
            });

            let ctx = prop.contexts.get(&guid);
            let ticket = ctx.map(|c| c.ticket).unwrap_or_default();
            let group_guid = ctx.and_then(|c| c.group_guid);
            let is_party = group_guid.is_some();
            let in_removed_party =
                group_guid.is_some_and(|gg| prop.removed_groups.contains(&gg));
            let (reason, slots, next_state) = if resp == Some(false) {
                (
                    LFG_UPDATETYPE_PROPOSAL_FAILED_LIKE_CPP,
                    &[][..],
                    LfgStateLikeCpp::None,
                )
            } else if in_removed_party {
                (
                    LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
                    &[][..],
                    LfgStateLikeCpp::None,
                )
            } else {
                (
                    LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP,
                    ctx.map_or(&[][..], |c| c.selected_dungeons.as_slice()),
                    LfgStateLikeCpp::Queued,
                )
            };
            let status_bytes = build_lfg_update_status_like_cpp(
                lfg_dungeons,
                ticket,
                reason,
                slots,
                roles,
                next_state,
                is_party,
            )
            .to_bytes();
            out.push(LfgTimeoutDeliveryLikeCpp {
                recipient_guid: guid,
                packet_bytes: status_bytes,
            });
        }
    }
    out
}

/// Expire role checks, proposals, and boot votes on an explicit `LfgQueueManagerLikeCpp`
/// (used by deterministic tests and `BossEncounterLfgContextLikeCpp::lfg_manager_override`).
#[must_use]
pub fn tick_lfg_timeouts_on_manager_like_cpp(
    mgr: &mut LfgQueueManagerLikeCpp,
    now_secs: i64,
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
) -> Vec<LfgTimeoutDeliveryLikeCpp> {
    let drained = drain_expired_lfg_timeouts_locked_like_cpp(mgr, now_secs);
    if drained.role_checks.is_empty() && drained.proposals.is_empty() {
        return Vec::new();
    }
    encode_drained_lfg_timeouts_like_cpp(drained, lfg_dungeons)
}

/// Expire role checks, proposals, and boot votes on `GLOBAL_LFG_MANAGER`, dropping the lock
/// before serializing any `CONNECTION_TYPE_REALM` packet (`LFGMgr::Update`, `LFGMgr.cpp:286-340`).
#[must_use]
pub fn tick_global_lfg_timeouts_like_cpp(
    now_secs: i64,
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
) -> Vec<LfgTimeoutDeliveryLikeCpp> {
    let drained = {
        let mut mgr = GLOBAL_LFG_MANAGER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        drain_expired_lfg_timeouts_locked_like_cpp(&mut mgr, now_secs)
    };
    if drained.role_checks.is_empty() && drained.proposals.is_empty() {
        return Vec::new();
    }
    encode_drained_lfg_timeouts_like_cpp(drained, lfg_dungeons)
}
