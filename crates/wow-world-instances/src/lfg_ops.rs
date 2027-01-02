// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dungeon Finder & LFG List client handler bodies (`LFGHandler.cpp`, Part-2 Wave P2.4 / #48).

use std::collections::{BTreeMap, BTreeSet};

use tracing::warn;
use wow_core::ObjectGuid;
use wow_packet::packets::lfg::{
    LfgJoinResult, LfgListApplyToGroupResult, LfgListSearchResults, LfgQueueStatus,
    LfgTeleportDenied,
};
use wow_packet::packets::misc::{
    DfBootPlayerVote, DfJoin, DfLeave, DfProposalResponse, DfSetRoles, DfTeleport, LfgBlackList,
    LfgListBlacklistEntry, LfgRideTicket, LfgUpdateStatus,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::dungeon_finding_handlers::DungeonFindingHandlerCxLikeCpp;
use crate::lfg_compatibility::{
    LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP, LfgLockInfoLikeCpp,
    evaluate_member_locked_dungeons_like_cpp, get_compatible_dungeons_like_cpp,
};
use crate::lfg_fanout::{
    build_lfg_update_status_like_cpp, collect_lfg_member_snapshots_like_cpp,
    fanout_leave_lfg_like_cpp, fanout_proposal_begin_like_cpp, fanout_proposal_response_like_cpp,
    fanout_role_check_update_like_cpp, snapshot_participants_like_cpp,
};
use crate::lfg_manager::{
    GLOBAL_LFG_MANAGER, LFG_JOIN_CANT_USE_DUNGEONS_LIKE_CPP, LFG_JOIN_DESERTER_PARTY_LIKE_CPP,
    LFG_JOIN_DESERTER_PLAYER_LIKE_CPP, LFG_JOIN_MEMBERS_NOT_PRESENT_LIKE_CPP,
    LFG_JOIN_NO_LFG_OBJECT_LIKE_CPP, LFG_JOIN_NO_SLOTS_LIKE_CPP, LFG_JOIN_OK_LIKE_CPP,
    LFG_JOIN_RANDOM_COOLDOWN_PARTY_LIKE_CPP, LFG_JOIN_RANDOM_COOLDOWN_PLAYER_LIKE_CPP,
    LFG_PROPOSAL_SUCCESS_LIKE_CPP, LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP,
    LFG_ROLE_LEADER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP, LFG_ROLECHECK_FINISHED_LIKE_CPP,
    LFG_ROLECHECK_INITIALITING_LIKE_CPP, LFG_TELEPORTERROR_DEAD_LIKE_CPP,
    LFG_TELEPORTERROR_FALLING_LIKE_CPP, LFG_TELEPORTERROR_IMMUNE_TO_SUMMONS_LIKE_CPP,
    LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP, LFG_TELEPORTERROR_ON_TRANSPORT_LIKE_CPP,
    LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP, LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP,
    LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP, LfgJoinOutcomeLikeCpp, LfgProposalOutcomeLikeCpp,
    LfgRoleCheckOutcomeLikeCpp, LfgStateLikeCpp,
};
use crate::lfg_rewards::LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP;
use crate::lfg_social_ignore::collect_online_lfg_social_ignore_snapshots_like_cpp;

fn order_lfg_proposal_members_like_cpp(
    players: &[(ObjectGuid, u8, Option<bool>)],
) -> Vec<(ObjectGuid, u8)> {
    let mut ordered = Vec::with_capacity(players.len());
    let mut tanks = Vec::new();
    let mut healers = Vec::new();
    let mut dps = Vec::new();
    let mut other = Vec::new();
    for &(guid, roles, _) in players {
        if roles & LFG_ROLE_LEADER_LIKE_CPP != 0 {
            ordered.push((guid, roles));
        } else {
            match roles & !LFG_ROLE_LEADER_LIKE_CPP {
                LFG_ROLE_TANK_LIKE_CPP => tanks.push((guid, roles)),
                LFG_ROLE_HEALER_LIKE_CPP => healers.push((guid, roles)),
                LFG_ROLE_DAMAGE_LIKE_CPP => dps.push((guid, roles)),
                _ => other.push((guid, roles)),
            }
        }
    }
    ordered.extend(tanks);
    ordered.extend(healers);
    ordered.extend(dps);
    ordered.extend(other);
    ordered
}

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl<'a> DungeonFindingHandlerCxLikeCpp<'a> {
    pub(crate) fn group_context_for_player(
        &self,
        _player_guid: ObjectGuid,
    ) -> (Option<ObjectGuid>, Vec<ObjectGuid>) {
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
        // C++ `LFGMgr::JoinLfg` (`LFGMgr.cpp:416-423`, `LFGHandler.cpp:33-36`): an incomplete
        // LFG group (`!FinishedDungeon && members < 5`) re-queues in `isContinue` mode,
        // forcing the active dungeon slot and bypassing `71328` cooldown.
        let lfg_group_snap = self
            .hub
            .shared()
            .core
            .player_group_owner_access_like_cpp()
            .lfg_group_dungeon_entry_for_player_like_cpp(player_guid);
        let continue_snap = lfg_group_snap.filter(|s| !s.dungeon_finished && s.members.len() < 5);
        let is_continue = continue_snap.is_some();
        let (group_guid, group_members) = if let Some(ref snap) = continue_snap {
            (
                Some(ObjectGuid::create_group(snap.group_guid)),
                snap.members.clone(),
            )
        } else if req.queue_as_group {
            self.group_context_for_player(player_guid)
        } else {
            (None, Vec::new())
        };
        // C++ `LFGHandler.cpp:47` & `LFGMgr.cpp:419-423`: strip `(type << 24)` tag byte;
        // `isContinue` forces the existing LFG group's active dungeon ID.
        let selected_dungeons: Vec<u32> = if let Some(ref snap) = continue_snap {
            let id = snap.dungeon_entry & 0x00FF_FFFF;
            if id != 0 {
                vec![id]
            } else {
                req.slots.iter().map(|slot| slot & 0x00FF_FFFF).collect()
            }
        } else {
            req.slots.iter().map(|slot| slot & 0x00FF_FFFF).collect()
        };
        let mut queue_slots = selected_dungeons.clone();
        let now = now_unix_secs();
        let is_party_join = group_guid.is_some() && group_members.len() > 1;
        let players: Vec<ObjectGuid> = if group_members.is_empty() {
            vec![player_guid]
        } else {
            group_members.clone()
        };
        let hub = self.hub.shared();
        let map_store = hub.catalogs.map_store().map(std::sync::Arc::as_ref);
        let map_diff_store = hub.catalogs.map_difficulty_store();
        let disable_mgr = hub.catalogs.disable_mgr.as_deref();
        let access_requirements = hub.catalogs.access_requirement_store.as_deref();
        let (member_snapshots, missing_member) =
            collect_lfg_member_snapshots_like_cpp(self, player_guid, &players);

        // C++ `LFGMgr::JoinLfg` RBAC & party/solo pre-checks (`LFGMgr.cpp:434-477`): strictly before locks.
        let mut precheck_error: Option<(u8, Vec<String>)> = if member_snapshots
            .get(&player_guid)
            .is_some_and(|m| !m.can_join_dungeon_finder)
        {
            Some((LFG_JOIN_NO_SLOTS_LIKE_CPP, Vec::new()))
        } else {
            None
        };
        if precheck_error.is_none() {
            for &guid in &players {
                if let Some(m) = member_snapshots.get(&guid) {
                    if guid != player_guid && !m.can_join_dungeon_finder {
                        precheck_error = Some((LFG_JOIN_NO_LFG_OBJECT_LIKE_CPP, Vec::new()));
                        break;
                    } else if m.has_deserter_aura {
                        precheck_error = Some((
                            if is_party_join {
                                LFG_JOIN_DESERTER_PARTY_LIKE_CPP
                            } else {
                                LFG_JOIN_DESERTER_PLAYER_LIKE_CPP
                            },
                            Vec::new(),
                        ));
                        break;
                    } else if !is_continue && m.has_cooldown_aura {
                        precheck_error = Some((
                            if is_party_join {
                                LFG_JOIN_RANDOM_COOLDOWN_PARTY_LIKE_CPP
                            } else {
                                LFG_JOIN_RANDOM_COOLDOWN_PLAYER_LIKE_CPP
                            },
                            Vec::new(),
                        ));
                        break;
                    } else if m.in_battleground_or_arena {
                        precheck_error = Some((LFG_JOIN_CANT_USE_DUNGEONS_LIKE_CPP, Vec::new()));
                        break;
                    } else if m.has_freeze_aura {
                        precheck_error = Some((LFG_JOIN_NO_SLOTS_LIKE_CPP, vec![m.name.clone()]));
                        break;
                    }
                }
            }
        }
        if precheck_error.is_none() && missing_member {
            precheck_error = Some((LFG_JOIN_MEMBERS_NOT_PRESENT_LIKE_CPP, Vec::new()));
        }
        if let Some((result, black_list_names)) = precheck_error {
            self.publication_like_cpp()
                .send_packet_realm(&LfgJoinResult {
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
                    black_list_names,
                });
            return;
        }

        // C++ `LFGMgr::JoinLfg` (`LFGMgr.cpp:519-526`): expand random queue and evaluate all 9
        // `GetLockedDungeons` gates for every local & remote party member before `GLOBAL_LFG_MANAGER`.
        if let Some(lfg_dungeons) = self.lfg_dungeons
            && !selected_dungeons.is_empty()
        {
            let first_random = selected_dungeons
                .first()
                .copied()
                .and_then(|id| lfg_dungeons.get(id))
                .filter(|d| d.type_id == wow_data::LFG_TYPE_RANDOM_LIKE_CPP);
            let mut lock_map: BTreeMap<ObjectGuid, BTreeMap<u32, LfgLockInfoLikeCpp>> =
                BTreeMap::new();
            let mut missing_names = Vec::new();
            let mut candidates: BTreeSet<u32> = if let Some(random_dungeon) = first_random {
                for &guid in &players {
                    if let Some(member) = member_snapshots.get(&guid) {
                        for (did, info) in evaluate_member_locked_dungeons_like_cpp(
                            member,
                            &[random_dungeon.id],
                            lfg_dungeons,
                            map_store,
                            disable_mgr,
                            access_requirements,
                            |cid| hub.core.lfg_season_is_active_like_cpp(cid),
                            |_, _| false,
                        ) {
                            lock_map.entry(guid).or_default().insert(did, info);
                            missing_names.push(member.name.clone());
                        }
                    }
                }
                if !lock_map.is_empty() || random_dungeon.group == 0 {
                    BTreeSet::new()
                } else {
                    lfg_dungeons.dungeons_by_random_like_cpp(random_dungeon.id)
                }
            } else {
                selected_dungeons.iter().copied().collect()
            };
            if !candidates.is_empty() {
                let candidate_ids: Vec<u32> = candidates.iter().copied().collect();
                let now_u64 = u64::try_from(now).unwrap_or(0);
                let lock_mgr_guard = hub
                    .core
                    .instance_lock_mgr
                    .as_ref()
                    .and_then(|m| m.read().ok());
                let active_lock_id = |guid: ObjectGuid, dungeon_id: u32| -> Option<u32> {
                    let d = lfg_dungeons.get(dungeon_id)?;
                    if d.type_id == wow_data::LFG_TYPE_RANDOM_LIKE_CPP {
                        return None;
                    }
                    let map = map_store?.get(d.map)?;
                    let md = map_diff_store?.get(d.map, d.difficulty)?;
                    let entries = wow_instances::MapDb2Entries {
                        map_id: d.map,
                        difficulty_id: d.difficulty,
                        lock_id: u32::from(md.lock_id),
                        reset_interval: match md.reset_interval {
                            1 => wow_instances::MapDifficultyResetInterval::Daily,
                            2 => wow_instances::MapDifficultyResetInterval::Weekly,
                            _ => wow_instances::MapDifficultyResetInterval::Anytime,
                        },
                        max_players: md.max_players,
                        is_flex_locking: map.is_flex_locking(),
                        is_using_encounter_locks: md.is_using_encounter_locks(),
                    };
                    lock_mgr_guard
                        .as_ref()?
                        .find_active_instance_lock_at(guid, &entries, now_u64)
                        .map(|lock| lock.instance_id)
                };
                (lock_map, missing_names) = get_compatible_dungeons_like_cpp(
                    &mut candidates,
                    &players,
                    is_continue,
                    |guid| {
                        if let Some(member) = member_snapshots.get(&guid) {
                            evaluate_member_locked_dungeons_like_cpp(
                                member,
                                &candidate_ids,
                                lfg_dungeons,
                                map_store,
                                disable_mgr,
                                access_requirements,
                                |cid| hub.core.lfg_season_is_active_like_cpp(cid),
                                |g, cid| active_lock_id(g, cid).is_some(),
                            )
                        } else {
                            let mut out = Vec::new();
                            for &cid in &candidate_ids {
                                if active_lock_id(guid, cid).is_some() {
                                    out.push((
                                        cid,
                                        LfgLockInfoLikeCpp {
                                            lock_status: LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP,
                                            required_item_level: lfg_dungeons
                                                .get(cid)
                                                .map_or(0, |d| d.required_item_level),
                                            current_item_level: 0,
                                        },
                                    ));
                                }
                            }
                            out
                        }
                    },
                    active_lock_id,
                    |guid| {
                        member_snapshots
                            .get(&guid)
                            .map(|m| m.name.clone())
                            .unwrap_or_default()
                    },
                );
            }
            if candidates.is_empty() {
                let black_list = lock_map
                    .into_iter()
                    .map(|(guid, entries)| LfgBlackList {
                        player_guid: Some(guid),
                        slots: entries
                            .into_iter()
                            .map(|(did, info)| LfgListBlacklistEntry {
                                slot: lfg_dungeons.get(did).map_or(did, |d| d.entry_like_cpp()),
                                reason: info.lock_status,
                                sub_reason1: i32::from(info.required_item_level),
                                sub_reason2: info.current_item_level,
                                soft_lock: 0,
                            })
                            .collect(),
                    })
                    .collect();
                self.publication_like_cpp()
                    .send_packet_realm(&LfgJoinResult {
                        ticket: LfgRideTicket {
                            requester_guid: player_guid,
                            id: 0,
                            ride_type: 1,
                            time: now,
                            unknown925: false,
                        },
                        result: LFG_JOIN_NO_SLOTS_LIKE_CPP,
                        result_detail: 0,
                        black_list,
                        black_list_names: missing_names,
                    });
                return;
            }
            queue_slots = candidates.into_iter().collect();
        }
        let ignore_snapshots =
            collect_online_lfg_social_ignore_snapshots_like_cpp(self.hub.shared().core);
        let (outcome, matched_proposal, contexts) = {
            let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            mgr.sync_social_ignore_snapshots_like_cpp(ignore_snapshots);
            mgr.sync_player_teams_like_cpp(member_snapshots.iter().map(|(&g, m)| (g, m.team)));
            let outcome = mgr.join_lfg_with_selected_dungeons_like_cpp(
                player_guid,
                group_guid,
                &group_members,
                req.roles,
                queue_slots,
                selected_dungeons,
                is_continue,
                now,
            );
            let matched_proposal = match &outcome {
                LfgJoinOutcomeLikeCpp::Queued {
                    matched_proposal_id: Some(pid),
                    ..
                } => mgr.get_proposal(*pid),
                _ => None,
            };
            let contexts = if let Some(prop) = &matched_proposal {
                snapshot_participants_like_cpp(&mgr, prop.players.iter().map(|&(g, _, _)| g))
            } else if let LfgJoinOutcomeLikeCpp::RoleCheckStarted { members, .. } = &outcome {
                snapshot_participants_like_cpp(&mgr, members.iter().map(|&(g, _, _)| g))
            } else {
                std::collections::HashMap::new()
            };
            (outcome, matched_proposal, contexts)
        };
        match outcome {
            LfgJoinOutcomeLikeCpp::Rejected { result } => {
                self.publication_like_cpp()
                    .send_packet_realm(&LfgJoinResult {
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
                self.publication_like_cpp()
                    .send_packet_realm(&LfgJoinResult {
                        ticket,
                        result: LFG_JOIN_OK_LIKE_CPP,
                        result_detail: 0,
                        black_list: Vec::new(),
                        black_list_names: Vec::new(),
                    });
                let status = build_lfg_update_status_like_cpp(
                    self.lfg_dungeons,
                    ticket,
                    LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP,
                    &slots,
                    roles,
                    LfgStateLikeCpp::Queued,
                    false,
                );
                self.publication_like_cpp().send_packet_realm(&status);
                if let Some(&first_slot) = status.slots.first() {
                    self.publication_like_cpp()
                        .send_packet_realm(&LfgQueueStatus {
                            ticket,
                            slot: first_slot,
                            avg_wait_time_me: u32::MAX,
                            avg_wait_time: u32::MAX,
                            avg_wait_time_by_role: [u32::MAX; 3],
                            last_needed: [1, 1, 3],
                            queued_time: 0,
                        });
                }
                if let Some(prop) = matched_proposal.as_ref() {
                    fanout_proposal_begin_like_cpp(self, player_guid, prop, &contexts);
                }
            }
            LfgJoinOutcomeLikeCpp::RoleCheckStarted { slots, members, .. } => {
                fanout_role_check_update_like_cpp(
                    self,
                    player_guid,
                    req.party_index.unwrap_or(0),
                    LFG_ROLECHECK_INITIALITING_LIKE_CPP,
                    true,
                    &slots,
                    &members,
                    &contexts,
                    None,
                    None,
                );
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
        let (group_guid, group_members) = self.group_context_for_player(player_guid);
        let mut pre_guids = group_members;
        pre_guids.push(player_guid);
        pre_guids.push(target);
        let (removed, contexts) = {
            let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            let contexts = snapshot_participants_like_cpp(&mgr, pre_guids);
            let removed = mgr.leave_lfg(target);
            (removed, contexts)
        };
        if !removed.is_empty() {
            fanout_leave_lfg_like_cpp(self, player_guid, &removed, &contexts, group_guid.is_some());
        }
    }

    /// `CMSG_DF_PROPOSAL_RESPONSE` (`0x3609`, `LFGHandler.cpp:69-74`).
    /// Returns `true` when `MakeNewGroup` formed/updated an LFG group containing
    /// the local player so the thunk can immediately invoke `LFGMgr::TeleportPlayer`.
    pub async fn handle_df_proposal_response(&mut self, mut pkt: WorldPacket) -> bool {
        let req = match DfProposalResponse::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DfProposalResponse parse failed: {error}"
                );
                return false;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return false;
        };
        let (outcome, started_run, contexts) = {
            let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            let contexts = mgr.get_proposal(req.proposal_id).map_or_else(
                std::collections::HashMap::new,
                |prop| {
                    snapshot_participants_like_cpp(&mgr, prop.players.iter().map(|&(g, _, _)| g))
                },
            );
            let outcome = mgr.update_proposal(req.proposal_id, player_guid, req.accepted);
            let started_run = if let LfgProposalOutcomeLikeCpp::Updated {
                slot,
                state,
                proposal_group_guid,
                is_new,
                ref players,
                ..
            } = outcome
                && state == LFG_PROPOSAL_SUCCESS_LIKE_CPP
                && let Some(lfg_dungeons) = self.lfg_dungeons
            {
                let teleport_players: Vec<ObjectGuid> = players
                    .iter()
                    .filter_map(|&(g, _, _)| {
                        let already_in_group = !is_new
                            && proposal_group_guid.is_some()
                            && contexts.get(&g).and_then(|c| c.group_guid) == proposal_group_guid;
                        (!already_in_group).then_some(g)
                    })
                    .collect();
                mgr.start_run_for_accepted_proposal_ex_like_cpp(
                    slot,
                    proposal_group_guid,
                    is_new,
                    players,
                    lfg_dungeons,
                    |len| rand::Rng::gen_range(&mut rand::thread_rng(), 0..len),
                )
                .map(|run_group_guid| {
                    let actual_dungeon_id = mgr
                        .active_dungeon_run_like_cpp(run_group_guid)
                        .map_or(slot & 0x00FF_FFFF, |run| run.actual_dungeon_id);
                    let actual_dungeon = lfg_dungeons.get(actual_dungeon_id);
                    let actual_dungeon_entry =
                        actual_dungeon.map_or(actual_dungeon_id, |d| d.entry_like_cpp());
                    let difficulty_id = actual_dungeon.map_or(0, |d| u32::from(d.difficulty));
                    // C++ `LFGMgr::MakeNewGroup` (`LFGMgr.cpp:1011-1018`): newcomers whose
                    // `GetSelectedRandomDungeon` is non-zero receive `71328`.
                    let random_cooldown_players: Vec<ObjectGuid> = teleport_players
                        .iter()
                        .copied()
                        .filter(|&g| {
                            mgr.get_selected_random_dungeon_like_cpp(g, lfg_dungeons)
                                .is_some()
                        })
                        .collect();
                    (
                        run_group_guid,
                        actual_dungeon_entry,
                        difficulty_id,
                        random_cooldown_players,
                        teleport_players,
                    )
                })
            } else {
                None
            };
            (outcome, started_run, contexts)
        };
        let mut should_teleport_local = false;
        if let LfgProposalOutcomeLikeCpp::Updated {
            proposal_id,
            slot,
            state,
            proposal_group_guid,
            is_new,
            players,
        } = outcome
        {
            if let Some((
                run_group_guid,
                actual_dungeon_entry,
                difficulty_id,
                random_cooldown_players,
                teleport_players,
            )) = started_run
            {
                let ordered = order_lfg_proposal_members_like_cpp(&players);
                let made = {
                    let core = self.hub.shared().core;
                    let group_owner = core.player_group_owner_access_like_cpp();
                    group_owner.make_or_update_lfg_group_like_cpp(
                        run_group_guid.counter() as u64,
                        &ordered,
                        difficulty_id,
                        actual_dungeon_entry,
                    )
                };
                if let Some(made) = made {
                    // C++ `LFGMgr::MakeNewGroup` (`LFGMgr.cpp:972-973`): teleport only newcomers
                    // (not existing members already inside the backfilled LFG group).
                    should_teleport_local = made.group.members.contains(&player_guid)
                        && teleport_players.contains(&player_guid);
                    // C++ `Group::Create` / `ConvertToLFG` / `RemoveMember` + `LFGMgr::_SaveToDB`
                    // (`LFGMgr.cpp:98-116, 993-1027`): execute outside all registry/map locks.
                    if let Some(port) = self.group_persistence.as_ref() {
                        if !made.persistence.is_empty() {
                            let req = wow_persistence::RepresentedGroupPersistenceRequestLikeCpp {
                                commands: made
                                    .persistence
                                    .iter()
                                    .copied()
                                    .map(wow_world_lifecycle::group_persistence_command_like_cpp)
                                    .collect(),
                                mode: wow_persistence::RepresentedGroupPersistenceModeLikeCpp::Sequential,
                            };
                            let outcome = port.persist_group_commands_like_cpp(req).await;
                            if !matches!(
                                outcome,
                                wow_persistence::RepresentedGroupPersistenceOutcomeLikeCpp::Applied { .. }
                            ) {
                                warn!(
                                    group_guid = made.group.group_guid,
                                    ?outcome,
                                    "failed to persist LFG MakeNewGroup group/member commands"
                                );
                            }
                        }
                        if let Some((db_store_id, dungeon, state)) = made.lfg_db_save {
                            let req = wow_persistence::RepresentedGroupPersistenceRequestLikeCpp {
                                commands: vec![
                                    wow_persistence::RepresentedGroupPersistenceCommandLikeCpp::DeleteLfgData {
                                        db_store_id,
                                    },
                                    wow_persistence::RepresentedGroupPersistenceCommandLikeCpp::InsertLfgData {
                                        db_store_id,
                                        dungeon,
                                        state,
                                    },
                                ],
                                mode: wow_persistence::RepresentedGroupPersistenceModeLikeCpp::Atomic,
                            };
                            let outcome = port.persist_group_commands_like_cpp(req).await;
                            if !matches!(
                                outcome,
                                wow_persistence::RepresentedGroupPersistenceOutcomeLikeCpp::Applied { .. }
                            ) {
                                warn!(
                                    group_guid = made.group.group_guid,
                                    db_store_id,
                                    ?outcome,
                                    "failed to persist LFG _SaveToDB lfg_data transaction"
                                );
                            }
                        }
                    }
                    let core = self.hub.shared().core;
                    let group_owner = core.player_group_owner_access_like_cpp();
                    group_owner.sync_lfg_group_and_apply_cooldown_like_cpp(
                        &made,
                        &random_cooldown_players,
                        &teleport_players,
                        LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
                    );
                    if let Some(registry) = core.player_registry() {
                        let vra = core.virtual_realm_address();
                        for surviving in &made.surviving_previous_groups {
                            wow_world_social::group_fanout::send_party_update(
                                surviving, registry, vra,
                            );
                        }
                        wow_world_social::group_fanout::send_party_update(
                            &made.group,
                            registry,
                            vra,
                        );
                    }
                }
            }
            fanout_proposal_response_like_cpp(
                self,
                player_guid,
                req.ticket,
                req.instance_id,
                proposal_id,
                slot,
                state,
                proposal_group_guid,
                is_new,
                &players,
                &contexts,
            );
        }
        should_teleport_local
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
        let (Some(group_guid), group_members) = self.group_context_for_player(player_guid) else {
            return;
        };
        let ignore_snapshots =
            collect_online_lfg_social_ignore_snapshots_like_cpp(self.hub.shared().core);
        let (outcome, matched_proposal, contexts) = {
            let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            mgr.sync_social_ignore_snapshots_like_cpp(ignore_snapshots);
            let mut contexts = snapshot_participants_like_cpp(&mgr, group_members);
            let outcome = mgr.update_role_check(group_guid, player_guid, req.roles_desired);
            let matched_proposal = match &outcome {
                LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued {
                    matched_proposal_id: Some(pid),
                    ..
                } => mgr.get_proposal(*pid),
                _ => None,
            };
            if let Some(prop) = &matched_proposal {
                contexts.extend(snapshot_participants_like_cpp(
                    &mgr,
                    prop.players.iter().map(|&(g, _, _)| g),
                ));
            }
            (outcome, matched_proposal, contexts)
        };
        let (status, slots, members, leader_guid) = match outcome {
            LfgRoleCheckOutcomeLikeCpp::NoActiveRoleCheck => return,
            LfgRoleCheckOutcomeLikeCpp::Pending { slots, members, .. } => {
                (LFG_ROLECHECK_INITIALITING_LIKE_CPP, slots, members, None)
            }
            LfgRoleCheckOutcomeLikeCpp::Failed {
                status,
                leader_guid,
                slots,
                members,
                ..
            } => (status, slots, members, Some(leader_guid)),
            LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued { slots, members, .. } => {
                (LFG_ROLECHECK_FINISHED_LIKE_CPP, slots, members, None)
            }
        };
        fanout_role_check_update_like_cpp(
            self,
            player_guid,
            req.party_index.unwrap_or(0),
            status,
            false,
            &slots,
            &members,
            &contexts,
            Some((player_guid, req.roles_desired)),
            leader_guid,
        );
        if let Some(prop) = matched_proposal.as_ref() {
            fanout_proposal_begin_like_cpp(self, player_guid, prop, &contexts);
        }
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
        let resolved_boot = {
            let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            mgr.update_boot_with_snapshot_like_cpp(player_guid, req.vote)
                .1
        };
        if let Some(snapshot) = resolved_boot {
            let now_secs = wow_world_core::session::connection_identity::unix_now();
            crate::lfg_fanout::fanout_boot_player_update_like_cpp(
                self,
                player_guid,
                &snapshot,
                now_secs,
                false,
            );
            if snapshot.passed
                && let Some(updated_group) =
                    crate::lfg_boot_and_roles::execute_lfg_boot_kick_on_pass_like_cpp(
                        self,
                        player_guid,
                        &snapshot,
                    )
                    .await
            {
                let core = self.hub.shared().core;
                if let Some(registry) = core.player_registry() {
                    wow_world_social::group_fanout::send_party_update(
                        &updated_group,
                        registry,
                        core.virtual_realm_address(),
                    );
                }
            }
        }
    }

    /// `CMSG_DF_TELEPORT` (`0x3619`, `LFGHandler.cpp:100-105`, `LFGMgr::TeleportPlayer` `LFGMgr.cpp:1357-1440`).
    ///
    /// Enforces C++ LFG group/dungeon lookup and canonical `Player` gates (`DEAD`, `FALLING`,
    /// `ON_TRANSPORT`, `IMMUNE_TO_SUMMONS`, `NO_RETURN_LOCATION`). Worldport execution and
    /// `SetBattlegroundEntryPoint` / `TeleportToBGEntryPoint` return-point transfer remain
    /// deferred to the dedicated LFG teleport wave.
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
        let core = self.hub.shared().core;
        let group_owner = core.player_group_owner_access_like_cpp();
        let lfg_dungeon_entry = group_owner
            .lfg_group_dungeon_entry_for_player_like_cpp(player_guid)
            .map(|snap| snap.dungeon_entry);
        let in_lfg_dungeon = {
            let mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            mgr.get_player_state(player_guid).is_some_and(|s| {
                matches!(
                    s.state,
                    LfgStateLikeCpp::Dungeon | LfgStateLikeCpp::FinishedDungeon
                )
            })
        };
        let dungeon_map_id = lfg_dungeon_entry
            .and_then(|entry| self.lfg_dungeons?.get(entry & 0x00FF_FFFF))
            .map(|d| d.map);
        let deny_reason = if lfg_dungeon_entry.is_none() && !in_lfg_dungeon {
            Some(LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP)
        } else if let Some(gates) = group_owner.lfg_teleport_player_gate_snapshot_like_cpp() {
            if req.teleport_out {
                // C++ `LFGMgr.cpp:1373-1381`: silent return on exit when not on dungeon map.
                None
            } else if !gates.is_alive {
                Some(LFG_TELEPORTERROR_DEAD_LIKE_CPP)
            } else if gates.is_falling_or_jumping {
                Some(LFG_TELEPORTERROR_FALLING_LIKE_CPP)
            } else if gates.in_vehicle {
                Some(LFG_TELEPORTERROR_ON_TRANSPORT_LIKE_CPP)
            } else if gates.is_charmed {
                Some(LFG_TELEPORTERROR_IMMUNE_TO_SUMMONS_LIKE_CPP)
            } else if gates.has_gm_freeze_aura
                || dungeon_map_id.is_some_and(|dmap| gates.current_map_id == dmap)
            {
                Some(LFG_TELEPORTERROR_NO_RETURN_LOCATION_LIKE_CPP)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(reason) = deny_reason {
            self.publication_like_cpp()
                .send_packet_realm(&LfgTeleportDenied { reason });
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
        let (group_guid, mut pre_guids) = self.group_context_for_player(player_guid);
        pre_guids.push(player_guid);
        let (removed, contexts) = {
            let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            let contexts = snapshot_participants_like_cpp(&mgr, pre_guids);
            let removed = mgr.leave_lfg(player_guid);
            (removed, contexts)
        };
        if !removed.is_empty() {
            fanout_leave_lfg_like_cpp(self, player_guid, &removed, &contexts, group_guid.is_some());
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
            let mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|p| p.into_inner());
            mgr.get_player_state(guid)
        });
        if let Some(st) = state {
            let is_party = st.group_guid.is_some();
            let reason = if st.state == LfgStateLikeCpp::Queued {
                LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP
            } else {
                LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP
            };
            let slots = if st.selected_dungeons.is_empty() {
                st.slots
            } else {
                st.selected_dungeons
            };
            let status = build_lfg_update_status_like_cpp(
                self.lfg_dungeons,
                st.ticket,
                reason,
                &slots,
                st.roles,
                st.state,
                is_party,
            );
            self.publication_like_cpp().send_packet_realm(&status);
        } else if send_empty_when_none {
            self.publication_like_cpp()
                .send_packet_realm(&LfgUpdateStatus::removed_from_queue());
        }
    }
}
