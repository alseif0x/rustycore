// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! LFG blacklist evaluation, member lock snapshot collection, and multi-player
//! `CONNECTION_TYPE_REALM` fanout helpers (`LFGHandler.cpp:233-582`,
//! `LFGMgr.cpp:627-1250`, `L27` / `#48`).
//!
//! **Lock discipline:** Every fanout helper runs strictly AFTER releasing
//! `GLOBAL_LFG_MANAGER`, `MapManager`, `InstanceLockMgr`, and `GroupRegistry`.
//! Remote delivery uses `send_realm_packet_to_guids_from_core_like_cpp` so no
//! new `PlayerRegistry` ownership edge is introduced.
//!
//! **Intentional departure contract (`LFGMgr.cpp:1095, 1115`):**
//! TrinityCore's `LFGMgr::UpdateProposal` mutates `updateData.updateType` from
//! `LFG_UPDATETYPE_GROUP_FOUND` (`11`) to `LFG_UPDATETYPE_REMOVED_FROM_QUEUE` (`8`)
//! inside the `proposal.players` loop on iteration 0, depriving participants 2..N
//! of `LFG_UPDATETYPE_GROUP_FOUND`. RustyCore constructs a fresh per-participant
//! `GROUP_FOUND` packet before the two `REMOVED_FROM_QUEUE` (`party=true/false`)
//! packets so every participant receives the complete state transition cleanly.

use std::collections::HashMap;

use wow_core::ObjectGuid;
use wow_data::LfgDungeonStoreLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::lfg::{
    LfgJoinResult, LfgProposalUpdate, LfgProposalUpdatePlayer, LfgRoleCheckUpdate,
    LfgRoleCheckUpdateMember, LfgRoleChosen,
};
use wow_packet::packets::misc::{
    LFG_QUEUE_DUNGEON_LIKE_CPP, LfgBlackList, LfgListBlacklist, LfgListBlacklistEntry,
    LfgPartyInfo, LfgRideTicket, LfgUpdateStatus,
};

use crate::dungeon_finding_handlers::DungeonFindingHandlerCxLikeCpp;
use crate::lfg_compatibility::{
    LfgMemberLockSnapshotLikeCpp, evaluate_member_locked_dungeons_like_cpp,
};
use crate::lfg_manager::{
    LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP, LFG_PROPOSAL_FAILED_LIKE_CPP,
    LFG_PROPOSAL_INITIATING_LIKE_CPP, LFG_PROPOSAL_SUCCESS_LIKE_CPP,
    LFG_ROLECHECK_ABORTED_LIKE_CPP, LFG_ROLECHECK_FINISHED_LIKE_CPP,
    LFG_ROLECHECK_NO_ROLE_LIKE_CPP, LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP,
    LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP, LFG_UPDATETYPE_GROUP_FOUND_LIKE_CPP,
    LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP, LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP,
    LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP, LFG_UPDATETYPE_PROPOSAL_DECLINED_LIKE_CPP,
    LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP, LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP,
    LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP, LfgProposalState, LfgQueueManagerLikeCpp,
    LfgStateLikeCpp,
};

/// Per-participant wire snapshot captured under `GLOBAL_LFG_MANAGER` so packet
/// construction and fanout execute strictly outside all locks.
#[derive(Debug, Clone)]
pub(crate) struct LfgParticipantWireContextLikeCpp {
    pub ticket: LfgRideTicket,
    pub selected_dungeons: Vec<u32>,
    pub group_guid: Option<ObjectGuid>,
}

impl LfgParticipantWireContextLikeCpp {
    pub(crate) fn from_manager(mgr: &LfgQueueManagerLikeCpp, guid: ObjectGuid) -> Self {
        if let Some(st) = mgr.get_player_state(guid) {
            let selected_dungeons = if st.selected_dungeons.is_empty() {
                st.slots
            } else {
                st.selected_dungeons
            };
            Self {
                ticket: st.ticket,
                selected_dungeons,
                group_guid: st.group_guid,
            }
        } else {
            Self {
                ticket: LfgRideTicket::default(),
                selected_dungeons: Vec::new(),
                group_guid: None,
            }
        }
    }
}

pub(crate) fn snapshot_participants_like_cpp(
    mgr: &LfgQueueManagerLikeCpp,
    guids: impl IntoIterator<Item = ObjectGuid>,
) -> HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp> {
    let mut out = HashMap::new();
    for guid in guids {
        out.insert(
            guid,
            LfgParticipantWireContextLikeCpp::from_manager(mgr, guid),
        );
    }
    out
}

pub(crate) fn send_lfg_realm_packet_from_core_like_cpp<P: ServerPacket>(
    core: &wow_world_core::session::SessionCore,
    local_guid: ObjectGuid,
    target_guid: ObjectGuid,
    packet: &P,
) {
    if target_guid == local_guid {
        core.packet_publication_access_like_cpp()
            .send_packet_realm(packet);
    } else {
        let bytes = packet.to_bytes();
        let _ = wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
            core,
            &[target_guid],
            &bytes,
        );
    }
}

pub(crate) fn send_lfg_realm_packet_to_target_like_cpp<P: ServerPacket>(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    target_guid: ObjectGuid,
    packet: &P,
) {
    send_lfg_realm_packet_from_core_like_cpp(cx.hub.shared().core, local_guid, target_guid, packet);
}

pub(crate) fn wire_slot_for_dungeon_like_cpp(
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
    dungeon_id: u32,
) -> u32 {
    let raw = dungeon_id & 0x00FF_FFFF;
    lfg_dungeons
        .and_then(|store| store.get(raw))
        .map_or(dungeon_id, |d| d.entry_like_cpp())
}

/// C++ `WorldSession::SendLfgUpdateStatus` (`LFGHandler.cpp:233-282`).
#[must_use]
pub(crate) fn build_lfg_update_status_like_cpp(
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
    ticket: LfgRideTicket,
    reason: u8,
    slots: &[u32],
    requested_roles: u8,
    state: LfgStateLikeCpp,
    is_party: bool,
) -> LfgUpdateStatus {
    let (joined, queued) = match reason {
        LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP | LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP => {
            (true, false)
        }
        LFG_UPDATETYPE_JOIN_QUEUE_LIKE_CPP | LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP => (true, true),
        LFG_UPDATETYPE_UPDATE_STATUS_LIKE_CPP => (
            state != LfgStateLikeCpp::Rolecheck && state != LfgStateLikeCpp::None,
            state == LfgStateLikeCpp::Queued,
        ),
        _ => (false, false),
    };
    LfgUpdateStatus {
        ticket,
        sub_type: LFG_QUEUE_DUNGEON_LIKE_CPP,
        reason,
        slots: slots
            .iter()
            .map(|&s| wire_slot_for_dungeon_like_cpp(lfg_dungeons, s))
            .collect(),
        requested_roles,
        suspended_players: Vec::new(),
        queue_map_id: 0,
        notify_ui: true,
        is_party,
        joined,
        lfg_joined: reason != LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
        queued,
        unused: false,
    }
}

/// C++ `WorldSession::SendLfgUpdateProposal` (`LFGHandler.cpp:450-493`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_lfg_proposal_update_for_recipient_like_cpp(
    lfg_dungeons: Option<&LfgDungeonStoreLikeCpp>,
    recipient_guid: ObjectGuid,
    proposal_id: u32,
    proposal_slot: u32,
    state: i8,
    proposal_group: Option<ObjectGuid>,
    is_new: bool,
    players: &[(ObjectGuid, u8, Option<bool>)],
    contexts: &HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
    fallback_ticket: Option<LfgRideTicket>,
    instance_id: u64,
) -> LfgProposalUpdate {
    let recipient_ctx = contexts.get(&recipient_guid);
    let recipient_group = recipient_ctx.and_then(|c| c.group_guid);
    let ticket = recipient_ctx
        .map(|c| c.ticket)
        .filter(|t| !t.requester_guid.is_empty() || t.id != 0)
        .or(fallback_ticket)
        .unwrap_or_default();
    // C++ `LFGHandler.cpp:454-461`: existing members of a backfilling LFG group receive
    // `ProposalSilent = true` and keep `proposal.dungeonId` instead of overriding with random.
    let silent = !is_new && recipient_group.is_some() && recipient_group == proposal_group;
    let mut dungeon_id = proposal_slot & 0x00FF_FFFF;
    if !silent
        && let Some(ctx) = recipient_ctx
        && !ctx.selected_dungeons.is_empty()
        && !ctx
            .selected_dungeons
            .iter()
            .any(|&s| (s & 0x00FF_FFFF) == dungeon_id)
        && let Some(&first_sel) = ctx.selected_dungeons.first()
    {
        dungeon_id = first_sel & 0x00FF_FFFF;
    }
    LfgProposalUpdate {
        ticket,
        instance_id,
        proposal_id,
        slot: wire_slot_for_dungeon_like_cpp(lfg_dungeons, dungeon_id),
        state,
        completed_mask: 0,
        encounter_mask: 0,
        unused: 0,
        valid_completed_mask: true,
        proposal_silent: silent,
        is_requeue: !is_new,
        players: players
            .iter()
            .map(|&(g, roles, resp)| {
                let p_group = contexts.get(&g).and_then(|c| c.group_guid);
                let same_party = recipient_group.is_some() && p_group == recipient_group;
                let my_party = if proposal_group.is_some() {
                    p_group == proposal_group
                } else {
                    g == recipient_guid || same_party
                };
                LfgProposalUpdatePlayer {
                    roles,
                    me: g == recipient_guid,
                    same_party,
                    my_party,
                    responded: resp.is_some(),
                    accepted: resp.unwrap_or(false),
                }
            })
            .collect(),
    }
}

/// Fan out `SMSG_LFG_UPDATE_STATUS(LFG_UPDATETYPE_PROPOSAL_BEGIN)` and
/// `SMSG_LFG_PROPOSAL_UPDATE(State = 0)` to every participant of a newly formed proposal.
pub(crate) fn fanout_proposal_begin_like_cpp(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    proposal: &LfgProposalState,
    contexts: &HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
) {
    for &(guid, roles, _) in &proposal.players {
        let ctx = contexts.get(&guid);
        let ticket = ctx.map(|c| c.ticket).unwrap_or_default();
        let slots: &[u32] = ctx.map_or(&[], |c| c.selected_dungeons.as_slice());
        let is_party = ctx.and_then(|c| c.group_guid).is_some();
        let status = build_lfg_update_status_like_cpp(
            cx.lfg_dungeons,
            ticket,
            LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP,
            slots,
            roles,
            LfgStateLikeCpp::Proposal,
            is_party,
        );
        send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &status);

        let prop_pkt = build_lfg_proposal_update_for_recipient_like_cpp(
            cx.lfg_dungeons,
            guid,
            proposal.proposal_id,
            proposal.slot,
            LFG_PROPOSAL_INITIATING_LIKE_CPP,
            proposal.group_guid,
            proposal.is_new,
            &proposal.players,
            contexts,
            None,
            0,
        );
        send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &prop_pkt);
    }
}

/// Fan out `SMSG_LFG_PROPOSAL_UPDATE` and completion/decline `SMSG_LFG_UPDATE_STATUS` packets
/// to every participant strictly outside `GLOBAL_LFG_MANAGER` (`LFGMgr.cpp:1082-1231`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fanout_proposal_response_like_cpp(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    fallback_ticket: LfgRideTicket,
    instance_id: u64,
    proposal_id: u32,
    slot: u32,
    state: i8,
    proposal_group: Option<ObjectGuid>,
    is_new: bool,
    players: &[(ObjectGuid, u8, Option<bool>)],
    contexts: &HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
) {
    let declined_groups: Vec<ObjectGuid> = if state == LFG_PROPOSAL_FAILED_LIKE_CPP {
        players
            .iter()
            .filter(|(_, _, resp)| *resp == Some(false))
            .filter_map(|(g, _, _)| contexts.get(g).and_then(|c| c.group_guid))
            .collect()
    } else {
        Vec::new()
    };

    for &(guid, roles, resp) in players {
        let fallback = (guid == local_guid).then_some(fallback_ticket);
        let prop_pkt = build_lfg_proposal_update_for_recipient_like_cpp(
            cx.lfg_dungeons,
            guid,
            proposal_id,
            slot,
            state,
            proposal_group,
            is_new,
            players,
            contexts,
            fallback,
            instance_id,
        );
        send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &prop_pkt);

        let ctx = contexts.get(&guid);
        let ticket = ctx
            .map(|c| c.ticket)
            .filter(|t| !t.requester_guid.is_empty() || t.id != 0)
            .unwrap_or_else(|| {
                if guid == local_guid {
                    fallback_ticket
                } else {
                    LfgRideTicket::default()
                }
            });
        let group_guid = ctx.and_then(|c| c.group_guid);
        let is_party = group_guid.is_some();

        if state == LFG_PROPOSAL_SUCCESS_LIKE_CPP {
            let group_found = build_lfg_update_status_like_cpp(
                cx.lfg_dungeons,
                ticket,
                LFG_UPDATETYPE_GROUP_FOUND_LIKE_CPP,
                &[],
                roles,
                LfgStateLikeCpp::Dungeon,
                false,
            );
            let removed_party = build_lfg_update_status_like_cpp(
                cx.lfg_dungeons,
                ticket,
                LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
                &[],
                roles,
                LfgStateLikeCpp::Dungeon,
                true,
            );
            let removed_solo = build_lfg_update_status_like_cpp(
                cx.lfg_dungeons,
                ticket,
                LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
                &[],
                roles,
                LfgStateLikeCpp::Dungeon,
                false,
            );
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &group_found);
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &removed_party);
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &removed_solo);
        } else if state == LFG_PROPOSAL_FAILED_LIKE_CPP {
            let is_decliner = resp == Some(false);
            let in_decliner_party = group_guid.is_some_and(|gg| declined_groups.contains(&gg));
            let (reason, slots, next_state) = if is_decliner {
                (
                    LFG_UPDATETYPE_PROPOSAL_DECLINED_LIKE_CPP,
                    &[][..],
                    LfgStateLikeCpp::None,
                )
            } else if in_decliner_party {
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
            let status = build_lfg_update_status_like_cpp(
                cx.lfg_dungeons,
                ticket,
                reason,
                slots,
                roles,
                next_state,
                is_party,
            );
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &status);
        }
    }
}

/// Fan out `SMSG_ROLE_CHOSEN` (when triggered by `CMSG_DF_SET_ROLES`), `SMSG_LFG_ROLE_CHECK_UPDATE`,
/// leader `SMSG_LFG_JOIN_RESULT` on failure, and abort/queued `SMSG_LFG_UPDATE_STATUS` to every
/// member of the role check (`LFGMgr.cpp:740-805`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fanout_role_check_update_like_cpp(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    party_index: u8,
    role_check_status: u8,
    is_beginning: bool,
    slots: &[u32],
    members: &[(ObjectGuid, u8, bool)],
    contexts: &HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
    role_chosen: Option<(ObjectGuid, u8)>,
    leader_guid: Option<ObjectGuid>,
) {
    let wire_slots: Vec<u32> = slots
        .iter()
        .map(|&s| wire_slot_for_dungeon_like_cpp(cx.lfg_dungeons, s))
        .collect();
    let chosen_pkt = role_chosen.map(|(player, role_mask)| LfgRoleChosen {
        player,
        role_mask,
        accepted: role_mask > 0,
    });
    let pkt = LfgRoleCheckUpdate {
        party_index,
        role_check_status,
        join_slots: wire_slots,
        bg_queue_ids: Vec::new(),
        group_finder_activity_id: 0,
        is_beginning,
        is_requeue: false,
        members: members
            .iter()
            .map(
                |&(guid, roles_desired, complete)| LfgRoleCheckUpdateMember {
                    guid,
                    roles_desired,
                    level: 80,
                    role_check_complete: complete,
                },
            )
            .collect(),
    };
    for &(guid, roles, _) in members {
        if let Some(ref chosen) = chosen_pkt {
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, chosen);
        }
        send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &pkt);
        let ctx = contexts.get(&guid);
        let ticket = ctx.map(|c| c.ticket).unwrap_or_default();
        if role_check_status == LFG_ROLECHECK_ABORTED_LIKE_CPP
            || role_check_status == LFG_ROLECHECK_NO_ROLE_LIKE_CPP
            || role_check_status == LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP
        {
            // C++ `LFGMgr::UpdateRoleCheck` (`LFGMgr.cpp:788-794`):
            // leader receives `LfgJoinResult(ROLE_CHECK_FAILED, state)` and every member
            // receives `LfgUpdateStatus(LFG_UPDATETYPE_ROLECHECK_FAILED = 7, is_party = true)`.
            if leader_guid == Some(guid) {
                let join_fail = LfgJoinResult {
                    ticket,
                    result: LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP,
                    result_detail: role_check_status,
                    black_list: Vec::new(),
                    black_list_names: Vec::new(),
                };
                send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &join_fail);
            }
            let status = build_lfg_update_status_like_cpp(
                cx.lfg_dungeons,
                ticket,
                LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP,
                &[],
                roles,
                LfgStateLikeCpp::None,
                true,
            );
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &status);
        } else if role_check_status == LFG_ROLECHECK_FINISHED_LIKE_CPP {
            let member_slots: &[u32] = ctx.map_or(slots, |c| c.selected_dungeons.as_slice());
            let status = build_lfg_update_status_like_cpp(
                cx.lfg_dungeons,
                ticket,
                LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP,
                member_slots,
                roles,
                LfgStateLikeCpp::Queued,
                true,
            );
            send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &status);
        }
    }
}

/// Fan out `SMSG_LFG_UPDATE_STATUS(REMOVED_FROM_QUEUE)` to every player removed by `LeaveLfg`
/// (`LFGMgr.cpp:651-664`).
pub(crate) fn fanout_leave_lfg_like_cpp(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    removed: &[ObjectGuid],
    contexts: &HashMap<ObjectGuid, LfgParticipantWireContextLikeCpp>,
    default_is_party: bool,
) {
    for &guid in removed {
        let ctx = contexts.get(&guid);
        let is_party =
            ctx.and_then(|c| c.group_guid).is_some() || default_is_party || removed.len() > 1;
        let ticket = ctx.map(|c| c.ticket).unwrap_or_default();
        let status = build_lfg_update_status_like_cpp(
            cx.lfg_dungeons,
            ticket,
            LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
            &[],
            0,
            LfgStateLikeCpp::None,
            is_party,
        );
        send_lfg_realm_packet_to_target_like_cpp(cx, local_guid, guid, &status);
    }
}

/// Collect lock-evaluation snapshots for `players` (local player + remote party members) without
/// nesting `PlayerRegistry` and `MapManager` locks.
pub(crate) fn collect_lfg_member_snapshots_like_cpp(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    players: &[ObjectGuid],
) -> (HashMap<ObjectGuid, LfgMemberLockSnapshotLikeCpp>, bool) {
    let hub = cx.hub.shared();
    let map_store = hub.catalogs.map_store().map(std::sync::Arc::as_ref);
    let item_stats_store = hub.catalogs.items.stats_store.as_deref();
    let group_owner = hub.core.player_group_owner_access_like_cpp();
    let dir_snapshots =
        group_owner.lfg_member_directory_snapshots_like_cpp(players, item_stats_store, map_store);
    let has_registry = dir_snapshots.is_some();
    let mut dir_map: HashMap<
        ObjectGuid,
        Option<wow_world_core::session::directory::PlayerLfgDirectorySnapshotLikeCpp>,
    > = dir_snapshots.unwrap_or_default().into_iter().collect();
    let mut member_snapshots = HashMap::with_capacity(players.len());
    let mut missing_member = false;
    for &guid in players {
        if let Some(s) = dir_map.remove(&guid).flatten() {
            let can_join = if guid == local_guid {
                hub.can_join_dungeon_finder_like_cpp()
            } else {
                s.can_join_dungeon_finder
            };
            member_snapshots.insert(
                guid,
                LfgMemberLockSnapshotLikeCpp {
                    guid: s.guid,
                    name: s.name,
                    expansion: s.active_expansion,
                    level: s.level,
                    team: s.team,
                    can_join_dungeon_finder: can_join,
                    map_id: s.map_id,
                    area_id: s.area_id,
                    in_battleground_or_arena: s.in_battleground_or_arena,
                    has_deserter_aura: s.has_deserter_aura,
                    has_cooldown_aura: s.has_cooldown_aura,
                    has_freeze_aura: s.has_freeze_aura,
                    avg_item_level: s.avg_item_level,
                    achievements: s.achievements,
                    rewarded_quests: s.rewarded_quests,
                    item_ids: s.item_ids,
                },
            );
        } else if guid == local_guid {
            let local_map = hub.core.player_map_id_like_cpp();
            let local_inst = hub
                .core
                .current_canonical_player_map_key_like_cpp()
                .map_or(0, |k| k.instance_id);
            let in_bg_or_arena = map_store
                .and_then(|s| s.get(u32::from(local_map)))
                .is_some_and(|m| {
                    m.is_battleground() || m.instance_type == wow_data::map::MAP_ARENA
                });
            let canonical = hub
                .core
                .canonical_map_manager
                .as_ref()
                .and_then(|mgr| mgr.lock().ok())
                .and_then(|guard| {
                    guard
                        .find_map(u32::from(local_map), local_inst)?
                        .map()
                        .get_typed_player(local_guid)
                        .map(|p| {
                            wow_world_core::session::directory::player_lfg_canonical_facts_like_cpp(
                                p,
                                item_stats_store,
                            )
                        })
                });
            let (
                level,
                _,
                area_id,
                has_deserter_aura,
                has_cooldown_aura,
                has_freeze_aura,
                avg_item_level,
                achievements,
                rewarded_quests,
                item_ids,
            ) = canonical.unwrap_or_else(|| {
                (
                    hub.player_level_like_cpp(),
                    true,
                    0,
                    false,
                    false,
                    false,
                    0.0,
                    std::collections::HashSet::new(),
                    std::collections::HashSet::new(),
                    std::collections::HashSet::new(),
                )
            });
            member_snapshots.insert(
                guid,
                LfgMemberLockSnapshotLikeCpp {
                    guid,
                    name: hub.player_name_like_cpp().unwrap_or_default(),
                    expansion: hub.core.expansion,
                    level,
                    team: wow_world_core::session::player_team_for_race_cpp(
                        hub.player_race_like_cpp(),
                    ),
                    can_join_dungeon_finder: hub.can_join_dungeon_finder_like_cpp(),
                    map_id: local_map,
                    area_id,
                    in_battleground_or_arena: in_bg_or_arena,
                    has_deserter_aura,
                    has_cooldown_aura,
                    has_freeze_aura,
                    avg_item_level,
                    achievements,
                    rewarded_quests,
                    item_ids,
                },
            );
        } else if has_registry {
            missing_member = true;
        }
    }
    (member_snapshots, missing_member)
}

/// Build per-recipient `SMSG_LFG_BOOT_PLAYER` (`0x2A35`, `LFGHandler.cpp:414-446`).
///
/// **Explicit contract vs TrinityCore `LFGHandler.cpp:419`:** `LFGMgr::InitBoot` stores
/// `cancelTime` in Unix seconds (`GameTime::GetGameTime() + 120`), while `LFGHandler.cpp:419`
/// divides `(cancelTime - now)` by `1000`, truncating `120s` to `0`. RustyCore intentionally
/// writes remaining seconds `(cancel_time_secs - now_secs).max(0)` while `in_progress` (and `0`
/// once finished) so the 3.4.3 client vote-kick countdown timer renders accurately.
#[must_use]
pub fn build_lfg_boot_player_for_recipient_like_cpp(
    snapshot: &crate::lfg_manager::LfgBootSnapshotLikeCpp,
    recipient_guid: ObjectGuid,
    now_secs: i64,
) -> wow_packet::packets::lfg::LfgBootPlayer {
    let total_votes = snapshot.votes.len() as u32;
    let boot_votes = snapshot.votes.values().filter(|&&v| v).count() as u32;
    let my_vote_opt = snapshot.votes.get(&recipient_guid).copied();
    let time_left = if snapshot.in_progress {
        snapshot
            .cancel_time_secs
            .saturating_sub(now_secs)
            .clamp(0, i64::from(i32::MAX)) as i32
    } else {
        0
    };
    wow_packet::packets::lfg::LfgBootPlayer {
        info: wow_packet::packets::lfg::LfgBootInfo {
            vote_in_progress: snapshot.in_progress,
            vote_passed: snapshot.passed,
            my_vote_completed: my_vote_opt.is_some(),
            my_vote: my_vote_opt.unwrap_or(false),
            target: snapshot.victim_guid,
            total_votes,
            boot_votes,
            time_left,
            votes_needed: snapshot.votes_needed,
            reason: snapshot.reason.clone(),
        },
    }
}

/// Fan out `SMSG_LFG_BOOT_PLAYER` (`0x2A35`) on `CONNECTION_TYPE_REALM` from a borrowed
/// `SessionCore` strictly outside `GLOBAL_LFG_MANAGER` (`LFGMgr.cpp:1283-1284` sets
/// `include_victim = true` on `InitBoot`; `LFGMgr.cpp:1336` sets `include_victim = false`
/// on `UpdateBoot` resolution).
pub fn fanout_boot_player_update_from_core_like_cpp(
    core: &wow_world_core::session::SessionCore,
    local_guid: ObjectGuid,
    snapshot: &crate::lfg_manager::LfgBootSnapshotLikeCpp,
    now_secs: i64,
    include_victim: bool,
) {
    for &guid in &snapshot.members {
        if !include_victim && guid == snapshot.victim_guid {
            continue;
        }
        let pkt = build_lfg_boot_player_for_recipient_like_cpp(snapshot, guid, now_secs);
        send_lfg_realm_packet_from_core_like_cpp(core, local_guid, guid, &pkt);
    }
}

/// Fan out `SMSG_LFG_BOOT_PLAYER` (`0x2A35`) on `CONNECTION_TYPE_REALM` strictly outside
/// `GLOBAL_LFG_MANAGER` (`LFGMgr.cpp:1283-1284` sets `include_victim = true` on `InitBoot`;
/// `LFGMgr.cpp:1336` sets `include_victim = false` on `UpdateBoot` resolution).
pub fn fanout_boot_player_update_like_cpp(
    cx: &DungeonFindingHandlerCxLikeCpp<'_>,
    local_guid: ObjectGuid,
    snapshot: &crate::lfg_manager::LfgBootSnapshotLikeCpp,
    now_secs: i64,
    include_victim: bool,
) {
    fanout_boot_player_update_from_core_like_cpp(
        cx.hub.shared().core,
        local_guid,
        snapshot,
        now_secs,
        include_victim,
    );
}

impl<'a> DungeonFindingHandlerCxLikeCpp<'a> {
    fn evaluate_member_blacklist_slots_like_cpp(
        &self,
        member: &LfgMemberLockSnapshotLikeCpp,
        candidate_ids: &[u32],
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
        now_u64: u64,
    ) -> Vec<LfgListBlacklistEntry> {
        let hub = self.hub.shared();
        let map_store = hub.catalogs.map_store().map(std::sync::Arc::as_ref);
        let map_diff_store = hub.catalogs.map_difficulty_store();
        let disable_mgr = hub.catalogs.disable_mgr.as_deref();
        let access_requirements = hub.catalogs.access_requirement_store.as_deref();
        let locks = {
            let lock_mgr_guard = hub
                .core
                .instance_lock_mgr
                .as_ref()
                .and_then(|m| m.read().ok());
            evaluate_member_locked_dungeons_like_cpp(
                member,
                candidate_ids,
                lfg_dungeons,
                map_store,
                disable_mgr,
                access_requirements,
                |cid| hub.core.lfg_season_is_active_like_cpp(cid),
                |guid, cid| {
                    (|| {
                        let d = lfg_dungeons.get(cid)?;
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
                    })()
                    .is_some()
                },
            )
        };
        let mut entries: Vec<LfgListBlacklistEntry> = locks
            .into_iter()
            .map(|(did, info)| LfgListBlacklistEntry {
                slot: wire_slot_for_dungeon_like_cpp(Some(lfg_dungeons), did),
                reason: info.lock_status,
                sub_reason1: i32::from(info.required_item_level),
                sub_reason2: info.current_item_level,
                soft_lock: 0,
            })
            .collect();
        entries.sort_unstable_by_key(|e| e.slot);
        entries
    }

    fn known_locked_candidate_ids_like_cpp(
        &self,
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
    ) -> Vec<u32> {
        let map_store = self
            .hub
            .shared()
            .catalogs
            .map_store()
            .map(std::sync::Arc::as_ref);
        lfg_dungeons
            .locked_dungeon_ids_like_cpp()
            .into_iter()
            .filter(|&cid| {
                lfg_dungeons.get(cid).is_some_and(|d| {
                    map_store.is_none_or(|ms| wow_data::lfg_dungeon_is_known_map_like_cpp(d, ms))
                })
            })
            .collect()
    }

    /// Live C++ `WorldSession::HandleRequestLfgListBlacklist` (`LFGHandler.cpp:558-582`) backed
    /// by `LFGMgr::GetLockedDungeons` (`LFGMgr.cpp:1726-1799`).
    pub(crate) fn send_live_lfg_list_blacklist_like_cpp(&self) {
        let (Some(player_guid), Some(lfg_dungeons)) =
            (self.hub.shared().core.player_guid(), self.lfg_dungeons)
        else {
            self.publication_like_cpp()
                .send_packet_realm(&LfgListBlacklist::empty());
            return;
        };
        let (snapshots, _) =
            collect_lfg_member_snapshots_like_cpp(self, player_guid, &[player_guid]);
        let Some(member) = snapshots.get(&player_guid) else {
            self.publication_like_cpp()
                .send_packet_realm(&LfgListBlacklist::empty());
            return;
        };
        let candidate_ids = self.known_locked_candidate_ids_like_cpp(lfg_dungeons);
        let now_u64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let entries = self.evaluate_member_blacklist_slots_like_cpp(
            member,
            &candidate_ids,
            lfg_dungeons,
            now_u64,
        );
        self.publication_like_cpp()
            .send_packet_realm(&LfgListBlacklist { entries });
    }

    /// Live C++ `WorldSession::SendLfgPartyLockInfo` (`LFGHandler.cpp:202-231`):
    /// silent when the player is not in a group; otherwise emits `SMSG_LFG_PARTY_INFO` (`0x2A36`)
    /// containing one `LfgBlackList` entry per other online party member (even when empty).
    pub(crate) fn send_live_lfg_party_lock_info_like_cpp(&self) {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let (Some(_group_guid), group_members) = self.group_context_for_player(player_guid) else {
            return;
        };
        let other_members: Vec<ObjectGuid> = group_members
            .into_iter()
            .filter(|&g| g != player_guid)
            .collect();
        let (snapshots, _) =
            collect_lfg_member_snapshots_like_cpp(self, player_guid, &other_members);
        let candidate_ids = self
            .lfg_dungeons
            .map(|d| self.known_locked_candidate_ids_like_cpp(d))
            .unwrap_or_default();
        let now_u64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut players = Vec::with_capacity(other_members.len());
        for pguid in other_members {
            let Some(member) = snapshots.get(&pguid) else {
                continue;
            };
            let slots = self
                .lfg_dungeons
                .map(|d| {
                    self.evaluate_member_blacklist_slots_like_cpp(
                        member,
                        &candidate_ids,
                        d,
                        now_u64,
                    )
                })
                .unwrap_or_default();
            players.push(LfgBlackList {
                player_guid: Some(pguid),
                slots,
            });
        }
        self.publication_like_cpp()
            .send_packet_realm(&LfgPartyInfo { players });
    }
}
