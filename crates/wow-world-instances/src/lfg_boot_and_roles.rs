// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `LFGMgr::CheckGroupRoles` (`LFGMgr.cpp:878-939`) and LFG vote-kick
//! (`InitBoot`/`UpdateBoot`, `LFGMgr.cpp:1260-1348`, `L27` / `#48`).

use std::collections::HashMap;

use wow_core::ObjectGuid;

use crate::lfg_manager::{
    GLOBAL_LFG_MANAGER, LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP, LFG_ROLE_DAMAGE_LIKE_CPP,
    LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_LEADER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP,
    LFG_TIME_BOOT_SECS_LIKE_CPP, LfgQueueManagerLikeCpp,
};

#[derive(Debug, Clone)]
pub struct LfgBootVoteState {
    pub group_guid: ObjectGuid,
    pub victim_guid: ObjectGuid,
    /// Ordered group member list for `SMSG_LFG_BOOT_PLAYER` fanout (`LFGMgr.cpp:1268-1284`).
    pub members: Vec<ObjectGuid>,
    pub votes: HashMap<ObjectGuid, bool>,
    pub total_voters: usize,
    pub votes_needed: u32,
    pub reason: String,
    /// Unix seconds after which `LFGMgr::Update` expires this boot vote (`LFGMgr.cpp:328, 1266`).
    pub cancel_time_secs: i64,
}

/// Owned snapshot of an active or resolved LFG vote-kick used to build
/// `SMSG_LFG_BOOT_PLAYER` (`0x2A35`) strictly outside `GLOBAL_LFG_MANAGER`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgBootSnapshotLikeCpp {
    pub group_guid: ObjectGuid,
    pub victim_guid: ObjectGuid,
    pub members: Vec<ObjectGuid>,
    pub votes: HashMap<ObjectGuid, bool>,
    pub votes_needed: u32,
    pub reason: String,
    pub cancel_time_secs: i64,
    pub in_progress: bool,
    pub passed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LfgBootVoteOutcomeLikeCpp {
    NoActiveBoot,
    Recorded { yes_votes: usize, no_votes: usize, passed: Option<bool> },
}

/// C++ `LFGMgr::CheckGroupRoles` (`LFGMgr.cpp:878-939`):
/// verifies via backtracking that every member role mask in `groles` can be assigned to
/// a valid 5-player WotLK composition (`1` Tank, `1` Healer, `3` DPS), ignoring `LEADER` (`0x01`).
#[must_use]
pub fn check_group_roles_like_cpp(groles: &mut [u8]) -> bool {
    if groles.is_empty() {
        return false;
    }
    let mut damage: u8 = 0;
    let mut tank: u8 = 0;
    let mut healer: u8 = 0;
    for i in 0..groles.len() {
        let role = groles[i] & !LFG_ROLE_LEADER_LIKE_CPP;
        if role == 0 {
            return false;
        }
        let has_d = (role & LFG_ROLE_DAMAGE_LIKE_CPP) != 0;
        let has_h = (role & LFG_ROLE_HEALER_LIKE_CPP) != 0;
        let has_t = (role & LFG_ROLE_TANK_LIKE_CPP) != 0;
        if has_d && (has_h || has_t) {
            groles[i] = role - LFG_ROLE_DAMAGE_LIKE_CPP;
            if check_group_roles_like_cpp(groles) {
                return true;
            }
            groles[i] = role;
        }
        if has_h && (has_d || has_t) {
            groles[i] = role - LFG_ROLE_HEALER_LIKE_CPP;
            if check_group_roles_like_cpp(groles) {
                return true;
            }
            groles[i] = role;
        }
        if has_t && (has_d || has_h) {
            groles[i] = role - LFG_ROLE_TANK_LIKE_CPP;
            if check_group_roles_like_cpp(groles) {
                return true;
            }
            groles[i] = role;
        }
        if has_d {
            if damage == 3 {
                return false;
            }
            damage += 1;
        } else if has_h {
            if healer == 1 {
                return false;
            }
            healer += 1;
        } else if has_t {
            if tank == 1 {
                return false;
            }
            tank += 1;
        }
    }
    usize::from(tank + healer + damage) == groles.len()
}

impl LfgQueueManagerLikeCpp {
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
        let voters = total_voters.max(1);
        let votes_needed = ((voters / 2) + 1) as u32;
        self.boots.insert(
            group_guid,
            LfgBootVoteState {
                group_guid,
                victim_guid,
                members: vec![initiator_guid, victim_guid],
                votes,
                total_voters: voters,
                votes_needed,
                reason: String::new(),
                cancel_time_secs: now_unix.saturating_add(LFG_TIME_BOOT_SECS_LIKE_CPP),
            },
        );
    }

    /// C++ `LFGMgr::InitBoot` (`LFGMgr.cpp:1260-1285`): start a 5-player vote-kick with
    /// `kicker => Agree`, `victim => Deny`, `votes_needed = LFG_GROUP_KICK_VOTES_NEEDED (3)`,
    /// and `cancel_time = now + LFG_TIME_BOOT (120s)`.
    pub fn init_boot_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        kicker_guid: ObjectGuid,
        victim_guid: ObjectGuid,
        members: Vec<ObjectGuid>,
        reason: String,
    ) -> LfgBootSnapshotLikeCpp {
        self.init_boot_at_like_cpp(
            group_guid,
            kicker_guid,
            victim_guid,
            members,
            reason,
            wow_world_core::session::connection_identity::unix_now(),
        )
    }

    /// Deterministic-timestamp variant of [`Self::init_boot_like_cpp`].
    pub fn init_boot_at_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        kicker_guid: ObjectGuid,
        victim_guid: ObjectGuid,
        members: Vec<ObjectGuid>,
        reason: String,
        now_unix: i64,
    ) -> LfgBootSnapshotLikeCpp {
        let mut votes = HashMap::new();
        votes.insert(kicker_guid, true);
        votes.insert(victim_guid, false);
        let cancel_time_secs = now_unix.saturating_add(LFG_TIME_BOOT_SECS_LIKE_CPP);
        let total_voters = members.len().max(1);
        let state = LfgBootVoteState {
            group_guid,
            victim_guid,
            members: members.clone(),
            votes: votes.clone(),
            total_voters,
            votes_needed: LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP,
            reason: reason.clone(),
            cancel_time_secs,
        };
        self.boots.insert(group_guid, state);
        LfgBootSnapshotLikeCpp {
            group_guid,
            victim_guid,
            members,
            votes,
            votes_needed: LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP,
            reason,
            cancel_time_secs,
            in_progress: true,
            passed: false,
        }
    }

    pub fn update_boot(&mut self, player_guid: ObjectGuid, agree: bool) -> LfgBootVoteOutcomeLikeCpp {
        self.update_boot_with_snapshot_like_cpp(player_guid, agree).0
    }

    /// C++ `LFGMgr::UpdateBoot` (`LFGMgr.cpp:1293-1348`): records one voter's choice (ignoring
    /// the victim and repeat votes) and returns `Some(LfgBootSnapshotLikeCpp)` only once the
    /// vote passes or fails (`LFGMgr.cpp:1328`).
    pub fn update_boot_with_snapshot_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        agree: bool,
    ) -> (LfgBootVoteOutcomeLikeCpp, Option<LfgBootSnapshotLikeCpp>) {
        let Some(group_guid) = self
            .players
            .get(&player_guid)
            .and_then(|p| p.group_guid)
            .or_else(|| {
                self.boots
                    .iter()
                    .find(|(_, b)| b.members.contains(&player_guid))
                    .map(|(&g, _)| g)
            })
            .or_else(|| self.boots.keys().next().copied())
        else {
            return (LfgBootVoteOutcomeLikeCpp::NoActiveBoot, None);
        };
        let Some(boot) = self.boots.get_mut(&group_guid) else {
            return (LfgBootVoteOutcomeLikeCpp::NoActiveBoot, None);
        };
        if boot.victim_guid == player_guid || boot.votes.contains_key(&player_guid) {
            return (LfgBootVoteOutcomeLikeCpp::NoActiveBoot, None);
        }
        boot.votes.insert(player_guid, agree);
        let yes_votes = boot.votes.values().filter(|&&v| v).count();
        let no_votes = boot.votes.values().filter(|&&v| !v).count();
        let needed = (boot.votes_needed as usize).max(1);
        let total_pool = boot.total_voters.max(boot.members.len()).max(boot.votes.len());
        let passed = if yes_votes >= needed {
            Some(true)
        } else if total_pool.saturating_sub(no_votes) < needed {
            Some(false)
        } else {
            None
        };
        let snapshot = if let Some(vote_passed) = passed {
            let removed = self.boots.remove(&group_guid).expect("present");
            Some(LfgBootSnapshotLikeCpp {
                group_guid: removed.group_guid,
                victim_guid: removed.victim_guid,
                members: removed.members,
                votes: removed.votes,
                votes_needed: removed.votes_needed,
                reason: removed.reason,
                cancel_time_secs: removed.cancel_time_secs,
                in_progress: false,
                passed: vote_passed,
            })
        } else {
            None
        };
        (
            LfgBootVoteOutcomeLikeCpp::Recorded {
                yes_votes,
                no_votes,
                passed,
            },
            snapshot,
        )
    }
}

/// Start a vote-kick on `GLOBAL_LFG_MANAGER` and return the snapshot for `SMSG_LFG_BOOT_PLAYER`
/// fanout strictly outside the mutex (`LFGMgr::InitBoot`, `LFGMgr.cpp:1260-1285`).
pub fn init_global_lfg_boot_at_like_cpp(
    group_guid: ObjectGuid,
    kicker_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    members: Vec<ObjectGuid>,
    reason: String,
    now_unix: i64,
) -> LfgBootSnapshotLikeCpp {
    let mut mgr = GLOBAL_LFG_MANAGER
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    mgr.init_boot_at_like_cpp(group_guid, kicker_guid, victim_guid, members, reason, now_unix)
}

/// Remove a player from `GLOBAL_LFG_MANAGER` (used by `LeaveLfg` and deterministic tests).
pub fn leave_global_lfg_player_like_cpp(player_guid: ObjectGuid) -> Vec<ObjectGuid> {
    let mut mgr = GLOBAL_LFG_MANAGER
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    mgr.leave_lfg(player_guid)
}
