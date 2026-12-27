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
    LFG_TIME_BOOT_SECS_LIKE_CPP, LfgQueueManagerLikeCpp, LfgStateLikeCpp,
};
use wow_packet::packets::misc::LfgRideTicket;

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
    Recorded {
        yes_votes: usize,
        no_votes: usize,
        passed: Option<bool>,
    },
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

    /// C++ `LFGMgr::IsVoteKickActive(gguid)` (`LFGMgr.cpp:1886-1889`).
    #[must_use]
    pub fn is_vote_kick_active_like_cpp(&self, group_guid: ObjectGuid) -> bool {
        self.boots.contains_key(&group_guid)
    }

    /// C++ `LFGGroupScript::OnRemoveMember` LFG manager cleanup on `GROUP_REMOVEMETHOD_KICK_LFG`
    /// (`LFGScripts.cpp:183-185`): clears the victim's player state, removes them from the active
    /// run's `participants` set, and returns `(dungeon_finished, active_run_dungeon_id)`.
    pub fn remove_kicked_player_from_lfg_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        victim_guid: ObjectGuid,
    ) -> (bool, Option<u32>) {
        let _ = self.leave_lfg(victim_guid);
        let Some(run) = self.active_runs.get_mut(&group_guid) else {
            return (false, None);
        };
        run.participants.retain(|&(guid, _)| guid != victim_guid);
        run.participant_selected_dungeons.remove(&victim_guid);
        (run.rewarded, Some(run.actual_dungeon_id))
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

    pub fn update_boot(
        &mut self,
        player_guid: ObjectGuid,
        agree: bool,
    ) -> LfgBootVoteOutcomeLikeCpp {
        self.update_boot_with_snapshot_like_cpp(player_guid, agree)
            .0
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
        let total_pool = boot
            .total_voters
            .max(boot.members.len())
            .max(boot.votes.len());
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

/// Query `LFGMgr::IsVoteKickActive(gguid)` on `GLOBAL_LFG_MANAGER` strictly outside other locks.
#[must_use]
pub fn is_global_lfg_vote_kick_active_like_cpp(group_guid: ObjectGuid) -> bool {
    let mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
    mgr.is_vote_kick_active_like_cpp(group_guid)
}

/// Remove a vote-kicked player from `GLOBAL_LFG_MANAGER` (`LFGScripts.cpp:183-185`),
/// returning `(dungeon_finished, active_run_dungeon_id)`.
pub fn remove_kicked_player_from_global_lfg_like_cpp(
    group_guid: ObjectGuid,
    victim_guid: ObjectGuid,
) -> (bool, Option<u32>) {
    let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
    mgr.remove_kicked_player_from_lfg_like_cpp(group_guid, victim_guid)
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
    let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
    mgr.init_boot_at_like_cpp(
        group_guid,
        kicker_guid,
        victim_guid,
        members,
        reason,
        now_unix,
    )
}

/// Remove a player from `GLOBAL_LFG_MANAGER` (used by `LeaveLfg` and deterministic tests).
pub fn leave_global_lfg_player_like_cpp(player_guid: ObjectGuid) -> Vec<ObjectGuid> {
    let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
    mgr.leave_lfg(player_guid)
}

/// Execute C++ `LFGMgr::UpdateBoot` kick-on-pass (`LFGMgr.cpp:1341-1346`,
/// `LFGScripts.cpp:183-204`, `Group.cpp:580-665`) strictly outside `GLOBAL_LFG_MANAGER`:
/// 1. Clear victim from `GLOBAL_LFG_MANAGER` (`players` + active run `participants`).
/// 2. Remove victim from `GroupRegistry` via `remove_member_lfg_kick_like_cpp`, decrementing
///    `lfg_kicks_left_like_cpp` and electing an online leader if the victim was leader.
/// 3. Persist `DeleteMember` (and optional `UpdateLeader`) via `group_persistence` outside locks.
/// 4. Remove `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) from victim (NO Deserter `71041` on kick).
/// 5. Emit `SMSG_LFG_UPDATE_STATUS(LFG_UPDATETYPE_LEADER_UNK1 = 1, is_party = true)` on realm.
/// 6. Deliver `ApplyGroupRemovalLikeCppCommand` (`send_group_uninvite: true`, with
///    `lfg_teleport_out_dungeon_map_id` so the victim teleports out of the dungeon via
///    `TeleportToBGEntryPoint`).
/// 7. Broadcast `SMSG_PARTY_UPDATE` to remaining group members.
/// 8. If dungeon is not `LFG_STATE_FINISHED_DUNGEON`, emit `SMSG_LFG_OFFER_CONTINUE` (`0x2A34`)
///    on `CONNECTION_TYPE_REALM` to the group leader.
pub(crate) async fn execute_lfg_boot_kick_on_pass_like_cpp(
    cx: &mut crate::dungeon_finding_handlers::DungeonFindingHandlerCxLikeCpp<'_>,
    voter_guid: ObjectGuid,
    snapshot: &LfgBootSnapshotLikeCpp,
) -> Option<wow_social::group::GroupInfo> {
    let victim_guid = snapshot.victim_guid;
    let group_guid_u64 = snapshot.group_guid.counter() as u64;
    let (run_finished, run_dungeon_id) =
        remove_kicked_player_from_global_lfg_like_cpp(snapshot.group_guid, victim_guid);

    let outcome = cx
        .hub
        .shared()
        .core
        .player_group_owner_access_like_cpp()
        .remove_member_lfg_kick_like_cpp(group_guid_u64, victim_guid, &snapshot.members)?;

    if let Some(port) = cx.group_persistence.as_ref()
        && !outcome.persistence.is_empty()
    {
        let req = wow_persistence::RepresentedGroupPersistenceRequestLikeCpp {
            commands: outcome
                .persistence
                .iter()
                .copied()
                .map(wow_world_lifecycle::group_persistence_command_like_cpp)
                .collect(),
            mode: wow_persistence::RepresentedGroupPersistenceModeLikeCpp::Sequential,
        };
        let _ = port.persist_group_commands_like_cpp(req).await;
    }

    // C++ `LFGScripts.cpp:197`: `SendLfgUpdateStatus(LFG_UPDATETYPE_LEADER_UNK1, true)`.
    let kicked_status = crate::lfg_fanout::build_lfg_update_status_like_cpp(
        cx.lfg_dungeons,
        wow_packet::packets::misc::LfgRideTicket {
            requester_guid: victim_guid,
            id: 0,
            ride_type: 6,
            time: wow_world_core::session::connection_identity::unix_now(),
            unknown925: false,
        },
        crate::lfg_manager::LFG_UPDATETYPE_LEADER_UNK1_LIKE_CPP,
        &[],
        0,
        crate::lfg_manager::LfgStateLikeCpp::None,
        true,
    );
    crate::lfg_fanout::send_lfg_realm_packet_to_target_like_cpp(
        cx,
        voter_guid,
        victim_guid,
        &kicked_status,
    );

    let raw_dungeon_id = if outcome.dungeon_entry != 0 {
        outcome.dungeon_entry & 0x00FF_FFFF
    } else {
        run_dungeon_id.unwrap_or(0) & 0x00FF_FFFF
    };
    let dungeon_map_id = (raw_dungeon_id != 0)
        .then(|| {
            cx.lfg_dungeons
                .and_then(|s| s.get(raw_dungeon_id))
                .map(|d| d.map)
        })
        .flatten();
    let offer_slot = if outcome.dungeon_entry != 0 {
        crate::lfg_fanout::wire_slot_for_dungeon_like_cpp(cx.lfg_dungeons, outcome.dungeon_entry)
    } else if raw_dungeon_id != 0 {
        crate::lfg_fanout::wire_slot_for_dungeon_like_cpp(cx.lfg_dungeons, raw_dungeon_id)
    } else {
        0
    };

    // Victim's own session clears `71328` (no Deserter `71041`), detaches group (`GroupUninvite`),
    // and worldports out of `dungeon_map_id` (when resolved, else sentinel `u32::MAX`).
    let removal_cmd = wow_world_core::session::mailbox::ApplyGroupRemovalLikeCppCommand {
        group_guid: group_guid_u64,
        category: outcome.group_category,
        party_type: wow_social::group::GROUP_TYPE_NONE_LIKE_CPP,
        send_group_destroyed: false,
        send_group_uninvite: true,
        refresh_visible_gameobjects_or_spellclicks: true,
        lfg_teleport_out_dungeon_map_id: Some(dungeon_map_id.unwrap_or(u32::MAX)),
    };
    cx.hub
        .shared()
        .core
        .player_group_owner_access_like_cpp()
        .deliver_lfg_kick_removal_command_like_cpp(victim_guid, removal_cmd);

    // C++ `LFGScripts.cpp:202-204`: offer backfill continue to the group leader when the
    // dungeon is not yet finished.
    let dungeon_finished = outcome.dungeon_finished || run_finished;
    if !dungeon_finished && offer_slot != 0 && !outcome.group.leader_guid.is_empty() {
        let offer = wow_packet::packets::lfg::LfgOfferContinue { slot: offer_slot };
        crate::lfg_fanout::send_lfg_realm_packet_to_target_like_cpp(
            cx,
            voter_guid,
            outcome.group.leader_guid,
            &offer,
        );
    }

    Some(outcome.group)
}

impl LfgQueueManagerLikeCpp {
    /// C++ `LFGGroupScript::OnRemoveMember` (`LFGScripts.cpp:172-186`): read prior state
    /// and remove `player_guid` from `GLOBAL_LFG_MANAGER` (players, active run, rolecheck,
    /// proposal, boot vote), restoring remaining `is_continue` group members to `Dungeon`.
    pub fn leave_lfg_member_from_group_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        player_guid: ObjectGuid,
    ) -> (LfgStateLikeCpp, Option<u32>, bool) {
        let run_info = self
            .active_runs
            .get(&group_guid)
            .map(|run| (run.actual_dungeon_id, run.rewarded));
        let prior_state = self
            .players
            .get(&player_guid)
            .map(|p| {
                if p.old_state == LfgStateLikeCpp::Dungeon
                    && p.state != LfgStateLikeCpp::FinishedDungeon
                {
                    LfgStateLikeCpp::Dungeon
                } else {
                    p.state
                }
            })
            .unwrap_or(match run_info {
                Some((_, true)) => LfgStateLikeCpp::FinishedDungeon,
                Some((_, false)) => LfgStateLikeCpp::Dungeon,
                None => LfgStateLikeCpp::None,
            });
        self.players.remove(&player_guid);
        if let Some(rc) = self.role_checks.remove(&group_guid) {
            for &m in &rc.members {
                if m != player_guid {
                    self.restore_or_remove_player_like_cpp(m);
                }
            }
        }
        let matching_pids: Vec<u32> = self
            .proposals
            .iter()
            .filter(|(_, p)| {
                p.group_guid == Some(group_guid)
                    || p.players.iter().any(|&(g, _, _)| g == player_guid)
            })
            .map(|(&pid, _)| pid)
            .collect();
        for pid in matching_pids {
            if let Some(prop) = self.proposals.remove(&pid) {
                for (g, _, _) in prop.players {
                    if g == player_guid {
                        continue;
                    }
                    if self.players.get(&g).and_then(|p| p.group_guid) == Some(group_guid) {
                        self.restore_or_remove_player_like_cpp(g);
                    } else if let Some(p) = self.players.get_mut(&g) {
                        p.state = LfgStateLikeCpp::Queued;
                        p.proposal_id = None;
                    }
                }
            }
        }
        if let Some(boot) = self.boots.get_mut(&group_guid) {
            boot.members.retain(|&g| g != player_guid);
            boot.votes.remove(&player_guid);
            if boot.victim_guid == player_guid || boot.members.is_empty() {
                self.boots.remove(&group_guid);
            }
        }
        if let Some(run) = self.active_runs.get_mut(&group_guid) {
            run.participants.retain(|&(g, _)| g != player_guid);
            run.participant_selected_dungeons.remove(&player_guid);
        }
        (
            prior_state,
            run_info.map(|(d, _)| d),
            run_info.is_some_and(|(_, r)| r),
        )
    }

    /// C++ `LFGMgr::RemoveGroupData` (`LFGMgr.cpp:1900-1920`) on LFG group disband.
    pub fn disband_lfg_group_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
    ) -> Vec<(ObjectGuid, LfgRideTicket, u8)> {
        self.active_runs.remove(&group_guid);
        self.role_checks.remove(&group_guid);
        self.boots.remove(&group_guid);
        let group_players: Vec<ObjectGuid> = self
            .players
            .iter()
            .filter(|(_, st)| st.group_guid == Some(group_guid))
            .map(|(&g, _)| g)
            .collect();
        let mut notify = Vec::new();
        for guid in group_players {
            if let Some(st) = self.players.remove(&guid)
                && st.state != LfgStateLikeCpp::Proposal
            {
                notify.push((guid, st.ticket, st.roles));
            }
        }
        notify
    }
}
