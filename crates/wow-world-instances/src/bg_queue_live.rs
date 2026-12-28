// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live global `BattlegroundMatchmakerLikeCpp` queue, invite, periodic reminder/expiry
//! tick, status query, and list orchestration (`BattleGroundHandler.cpp`,
//! `BattlegroundMgr.cpp`, `BattlegroundQueue.cpp`, `L16` / `#48`).
//!
//! **Lock discipline:** `GLOBAL_BG_MATCHMAKER` is never held across packet serialization
//! delivery, `PlayerRegistry` sends, or `MapManager` locks.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_data::{
    BATTLEGROUND_AA_LIKE_CPP, BATTLEGROUND_RB_LIKE_CPP, BattlemasterListStore, MAP_ARENA_LIKE_CPP,
};
use wow_entities::{PlayerBattlegroundQueueSlotLikeCpp, PlayerBattlegroundQueueTypeIdLikeCpp};
use wow_packet::ServerPacket;
use wow_packet::packets::battleground_status::{
    BattlefieldList, BattlefieldStatusActive, BattlefieldStatusFailed, BattlefieldStatusHeader,
    BattlefieldStatusNeedConfirmation, BattlefieldStatusNone, BattlefieldStatusQueued,
    RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP, bg_join_result,
};
use wow_packet::packets::misc::LfgRideTicket;
use wow_world_core::session::connection_identity::{unix_now, unix_now_ms_like_cpp};
use wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp;
use wow_world_core::session::{
    HubRef, SessionCore, battleground_queue_type_id_from_packed_like_cpp,
};

use crate::battleground_handlers::BattlegroundHandlerCxLikeCpp;
use crate::bg_match_tracker::BgTeamLikeCpp;
use crate::bg_matchmaker::{
    BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP, BattlegroundMatchmakerLikeCpp,
    BgQueueBracketConfigLikeCpp, BgQueueTickOutcomeLikeCpp,
};

/// C++ `PLAYER_MAX_BATTLEGROUND_QUEUES` (`SharedDefines.h:192`).
pub const PLAYER_MAX_BATTLEGROUND_QUEUES_LIKE_CPP: usize = 3;
/// C++ `SPELL_BG_DESERTER` (`Battleground.h` / `Player.cpp`).
pub const SPELL_BG_DESERTER_LIKE_CPP: u32 = 26_013;
/// C++ GM Freeze aura (`BattleGroundHandler.cpp:373`).
pub const SPELL_GM_FREEZE_LIKE_CPP: u32 = 9_454;

/// Realm packet scheduled by [`tick_global_bg_matchmaker_like_cpp`] or a live join/leave pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgTickDeliveryLikeCpp {
    pub recipient_guid: ObjectGuid,
    pub packet_bytes: Vec<u8>,
}

/// Live per-player queue slot tracked beside [`BattlegroundMatchmakerLikeCpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlayerBgLiveQueueSlotLikeCpp {
    pub slot: u32,
    pub packed_queue_id: u64,
    pub queue_type_id: PlayerBattlegroundQueueTypeIdLikeCpp,
    pub bracket_id: u8,
    pub map_id: u32,
    pub range_min: u8,
    pub range_max: u8,
    pub join_time_secs: i64,
    pub join_time_ms: u64,
    pub as_group: bool,
    pub role: u8,
    pub invited_instance_id: Option<u32>,
    pub invite_expires_ms: Option<u64>,
    pub active_instance_id: Option<u32>,
    pub assigned_team: Option<BgTeamLikeCpp>,
}

#[derive(Debug, Default)]
pub(crate) struct GlobalBgMatchmakerStateLikeCpp {
    pub matchmaker: BattlegroundMatchmakerLikeCpp,
    pub active_queues: HashMap<(u64, u8), BgQueueBracketConfigLikeCpp>,
    pub player_slots: HashMap<ObjectGuid, Vec<PlayerBgLiveQueueSlotLikeCpp>>,
}

pub(crate) static GLOBAL_BG_MATCHMAKER: LazyLock<Mutex<GlobalBgMatchmakerStateLikeCpp>> =
    LazyLock::new(|| Mutex::new(GlobalBgMatchmakerStateLikeCpp::default()));

/// Toggle C++ `BattlegroundMgr::ToggleTesting()` (1v1 minimum team size) on the live global matchmaker.
pub fn set_global_bg_matchmaker_testing_mode_like_cpp(enabled: bool) {
    let mut state = GLOBAL_BG_MATCHMAKER
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    state.matchmaker.testing_mode = enabled;
}

/// Pack a C++ `BattlegroundQueueTypeId` into its 64-bit wire `QueueID`.
#[must_use]
pub const fn pack_battleground_queue_id_like_cpp(
    queue_type_id: PlayerBattlegroundQueueTypeIdLikeCpp,
) -> u64 {
    (queue_type_id.battlemaster_list_id as u64)
        | (((queue_type_id.queue_type & 0x0F) as u64) << 16)
        | ((queue_type_id.rated as u64) << 20)
        | (((queue_type_id.team_size & 0x3F) as u64) << 24)
        | 0x1F10_0000_0000_0000
}

#[must_use]
pub(crate) fn bg_team_from_race_like_cpp(race: u8) -> BgTeamLikeCpp {
    match race {
        1 | 3 | 4 | 7 | 11 => BgTeamLikeCpp::Alliance,
        _ => BgTeamLikeCpp::Horde,
    }
}

/// WotLK 3.4.3 level bracket (`10-19`, `20-29`, ..., `70-79`, `80`).
#[must_use]
pub(crate) fn bg_bracket_for_level_like_cpp(level: u8, min_lvl: u8, max_lvl: u8) -> (u8, u8, u8) {
    let clamped = level.clamp(min_lvl.max(1), max_lvl.max(min_lvl.max(1)));
    if clamped >= 80 {
        (8, 80, 80)
    } else if clamped < 10 {
        (0, min_lvl.max(1), 9.min(max_lvl))
    } else {
        let dec = clamped / 10;
        let lo = (dec * 10).max(min_lvl);
        let hi = (dec * 10 + 9).min(max_lvl);
        (dec, lo, hi)
    }
}

#[must_use]
pub(crate) fn make_ticket_like_cpp(
    player_guid: ObjectGuid,
    slot: u32,
    join_time_secs: i64,
) -> LfgRideTicket {
    LfgRideTicket {
        requester_guid: player_guid,
        id: slot,
        ride_type: RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP,
        time: join_time_secs,
        unknown925: false,
    }
}

#[must_use]
pub(crate) fn make_status_header_like_cpp(
    player_guid: ObjectGuid,
    slot: &PlayerBgLiveQueueSlotLikeCpp,
    instance_id: u32,
) -> BattlefieldStatusHeader {
    BattlefieldStatusHeader {
        ticket: make_ticket_like_cpp(player_guid, slot.slot, slot.join_time_secs),
        queue_ids: vec![slot.packed_queue_id],
        range_min: slot.range_min,
        range_max: slot.range_max,
        team_size: slot.queue_type_id.team_size,
        instance_id,
        registered_match: slot.queue_type_id.rated,
        tournament_rules: false,
    }
}

impl GlobalBgMatchmakerStateLikeCpp {
    pub(crate) fn allocate_free_slot_like_cpp(&self, player_guid: ObjectGuid) -> Option<u32> {
        let slots = self.player_slots.get(&player_guid);
        for candidate in 0..(PLAYER_MAX_BATTLEGROUND_QUEUES_LIKE_CPP as u32) {
            if !slots.is_some_and(|list| list.iter().any(|s| s.slot == candidate)) {
                return Some(candidate);
            }
        }
        None
    }

    /// Apply one `BgQueueTickOutcomeLikeCpp` onto tracked `player_slots` and produce
    /// realm packets (`NeedConfirmation` for invites/reminders, `StatusNone` for expiries).
    pub(crate) fn apply_tick_outcome_like_cpp(
        &mut self,
        queue_id: u64,
        outcome: BgQueueTickOutcomeLikeCpp,
        now_ms: u64,
        deliveries: &mut Vec<BgTickDeliveryLikeCpp>,
    ) {
        for expired_guid in outcome.expired_players {
            if let Some(slots) = self.player_slots.get_mut(&expired_guid)
                && let Some(pos) = slots
                    .iter()
                    .position(|s| s.packed_queue_id == queue_id && s.active_instance_id.is_none())
            {
                let removed = slots.remove(pos);
                let pkt = BattlefieldStatusNone {
                    ticket: make_ticket_like_cpp(
                        expired_guid,
                        removed.slot,
                        removed.join_time_secs,
                    ),
                };
                deliveries.push(BgTickDeliveryLikeCpp {
                    recipient_guid: expired_guid,
                    packet_bytes: pkt.to_bytes(),
                });
            }
        }

        for invite in outcome.invites {
            if let Some(slots) = self.player_slots.get_mut(&invite.player_guid)
                && let Some(slot) = slots.iter_mut().find(|s| {
                    s.packed_queue_id == invite.queue_id && s.active_instance_id.is_none()
                })
            {
                slot.invited_instance_id = Some(invite.instance_id);
                slot.invite_expires_ms = Some(now_ms.saturating_add(invite.invite_timeout_ms));
                slot.assigned_team = Some(invite.team);
                slot.map_id = invite.map_id;
                let pkt = BattlefieldStatusNeedConfirmation {
                    hdr: make_status_header_like_cpp(invite.player_guid, slot, invite.instance_id),
                    map_id: invite.map_id,
                    timeout: invite.invite_timeout_ms.min(u64::from(u32::MAX)) as u32,
                    role: slot.role,
                };
                deliveries.push(BgTickDeliveryLikeCpp {
                    recipient_guid: invite.player_guid,
                    packet_bytes: pkt.to_bytes(),
                });
            }
        }
    }

    pub(crate) fn tick_all_queues_like_cpp(&mut self, now_ms: u64) -> Vec<BgTickDeliveryLikeCpp> {
        let mut deliveries = Vec::new();
        let queue_entries: Vec<((u64, u8), BgQueueBracketConfigLikeCpp)> =
            self.active_queues.iter().map(|(&k, &v)| (k, v)).collect();
        for ((queue_id, bracket_id), cfg) in queue_entries {
            let outcome = self
                .matchmaker
                .update_queue_like_cpp(cfg, bracket_id, now_ms);
            self.apply_tick_outcome_like_cpp(queue_id, outcome, now_ms, &mut deliveries);
        }
        deliveries
    }
}

/// Periodic world-loop tick (`BattlegroundMgr::Update`, `BattlegroundQueue::BattlegroundQueueUpdate`):
/// emits 20s reminders (`BattlefieldStatusNeedConfirmation`), 90s expiries
/// (`BattlefieldStatusNone`), backfill invites, and newly matched BG invites on
/// `CONNECTION_TYPE_REALM`. Lock is dropped before returning.
pub fn tick_global_bg_matchmaker_like_cpp(now_ms: u64) -> Vec<BgTickDeliveryLikeCpp> {
    let mut state = GLOBAL_BG_MATCHMAKER
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    state.tick_all_queues_like_cpp(now_ms)
}

/// Deliver pre-serialized realm BG packets to either the local session or online peers.
pub(crate) fn deliver_bg_realm_packets_like_cpp(
    core: &SessionCore,
    local_guid: ObjectGuid,
    deliveries: Vec<BgTickDeliveryLikeCpp>,
) {
    for item in deliveries {
        if item.recipient_guid == local_guid {
            core.send_raw_packet_realm(&item.packet_bytes);
        } else {
            let _ = send_realm_packet_to_guids_from_core_like_cpp(
                core,
                &[item.recipient_guid],
                &item.packet_bytes,
            );
        }
    }
}

/// Read whether the canonical player currently has aura `spell_id` (applied or runtime).
pub(crate) fn player_has_bg_aura_like_cpp(core: &SessionCore, spell_id: u32) -> bool {
    core.with_owned_player_like_cpp(|player| {
        let auras = &player.unit().subsystems().auras;
        auras.has_aura_spell_like_cpp(spell_id)
            || auras
                .runtime_applications_like_cpp()
                .values()
                .any(|app| app.spell_id == spell_id as i32)
    })
    .unwrap_or(false)
}

fn read_player_level_and_team_like_cpp(core: &SessionCore) -> Option<(u8, BgTeamLikeCpp)> {
    core.with_owned_player_like_cpp(|player| {
        let unit = player.unit();
        let level = unit.data().level.clamp(1, i32::from(u8::MAX)) as u8;
        let team = bg_team_from_race_like_cpp(unit.data().race);
        (level, team)
    })
}

fn build_queue_bracket_cfg_like_cpp(
    battlemaster_lists: &BattlemasterListStore,
    packed_queue_id: u64,
    queue_type_id: PlayerBattlegroundQueueTypeIdLikeCpp,
) -> Option<(u32, u8, u8, BgQueueBracketConfigLikeCpp)> {
    let list_id = u32::from(queue_type_id.battlemaster_list_id);
    let entry = battlemaster_lists.get(list_id)?;
    let meta = battlemaster_lists.queue_meta_for_like_cpp(list_id);
    let map_id = meta.map_ids.first().copied().unwrap_or(489);
    let cfg = if entry.instance_type == MAP_ARENA_LIKE_CPP || list_id == BATTLEGROUND_AA_LIKE_CPP {
        let team_size = usize::from(queue_type_id.team_size.max(2));
        BgQueueBracketConfigLikeCpp::for_arena_like_cpp(
            map_id,
            packed_queue_id,
            team_size,
            queue_type_id.rated,
        )
    } else if let Some(wotlk) =
        BgQueueBracketConfigLikeCpp::for_wotlk_bg_map_like_cpp(map_id as u16, packed_queue_id)
    {
        wotlk
    } else {
        BgQueueBracketConfigLikeCpp {
            map_id,
            queue_id: packed_queue_id,
            min_players_per_team: usize::from(meta.min_players.max(1)),
            max_players_per_team: (meta.max_players as usize)
                .max(usize::from(meta.min_players.max(1))),
            is_arena: false,
            rated: false,
            max_rating_diff: 0,
            rating_discard_ms: 0,
        }
    };
    Some((map_id, meta.min_level, meta.max_level, cfg))
}

/// Shared C++ `Player::GetBGAccessByLevel` (`Player.cpp:24343-24359`) +
/// `BattlegroundMgr::SendBattlegroundList` (`BattlegroundMgr.cpp:466-480`) for both
/// `CMSG_BATTLEMASTER_HELLO` (`BattleGroundHandler.cpp:43-64`) and
/// `GossipOptionNpc::Battlemaster` (`Player.cpp:13739-13751`).
///
/// Returns `true` when `creature_entry` resolved to a known battleground type (even if
/// the player failed the level-bracket check and received `LANG_YOUR_BG_LEVEL_REQ_ERROR`),
/// and `false` when the NPC has no battlemaster mapping (`BATTLEGROUND_TYPE_NONE`).
pub fn send_battleground_list_for_npc_like_cpp(
    hub: HubRef<'_>,
    battlemaster_lists: &BattlemasterListStore,
    unit_guid: ObjectGuid,
    creature_entry: u32,
) -> bool {
    let bg_type_id = battlemaster_lists.battlemaster_bg_for_entry_like_cpp(creature_entry);
    if bg_type_id == wow_data::BATTLEGROUND_TYPE_NONE_LIKE_CPP {
        return false;
    }

    // `Player::GetBGAccessByLevel`: check template existence and `[min_level, max_level]`
    // with level capped at WotLK `DEFAULT_MAX_LEVEL` (80).
    let Some(player_level) = hub
        .core
        .with_owned_player_like_cpp(|player| player.unit().data().level.min(80) as u8)
    else {
        return true;
    };
    let meta = battlemaster_lists.queue_meta_for_like_cpp(bg_type_id);
    if battlemaster_lists.get(bg_type_id).is_none()
        || player_level < meta.min_level
        || player_level > meta.max_level
    {
        // C++ `LANG_YOUR_BG_LEVEL_REQ_ERROR = 715`
        hub.core.send_notification_like_cpp(
            "You don't meet Battleground level requirements".to_string(),
        );
        return true;
    }

    let pkt = BattlefieldList {
        battlemaster_guid: unit_guid,
        battlemaster_param: 0,
        battlemaster_list_id: bg_type_id as i32,
        min_level: meta.min_level,
        max_level: meta.max_level,
        battlefields: Vec::new(),
        pvp_anywhere: unit_guid.is_empty(),
        has_random_win_today: false,
    };
    hub.core.send_packet_realm(&pkt);
    true
}

/// Live `CMSG_BATTLEMASTER_HELLO` (`BattleGroundHandler.cpp:43-64`, `Player::GetBGAccessByLevel`
/// `Player.cpp:24343-24359`, `BattlegroundMgr::SendBattlegroundList` `BattlegroundMgr.cpp:466-480`).
pub(crate) fn handle_live_battlemaster_hello_like_cpp(
    cx: &mut BattlegroundHandlerCxLikeCpp<'_>,
    battlemaster_lists: &BattlemasterListStore,
    unit_guid: ObjectGuid,
) {
    // Pause NPC movement and update home position to current position, returning its creature entry.
    let Some(creature_entry) = cx.hub.core.mutate_world_creature(unit_guid, |creature| {
        creature.unit_mut().subsystems_mut().motion.pause_movement();
        let current_pos = creature.unit().world().position();
        creature.set_ai_home_position(current_pos);
        creature.entry()
    }) else {
        return;
    };

    let _ = send_battleground_list_for_npc_like_cpp(
        cx.hub.shared(),
        battlemaster_lists,
        unit_guid,
        creature_entry,
    );
}

/// Live `CMSG_BATTLEFIELD_LIST` -> `SMSG_BATTLEFIELD_LIST` (`CONNECTION_TYPE_REALM`).
pub(crate) fn handle_live_battlefield_list_like_cpp(
    cx: &mut BattlegroundHandlerCxLikeCpp<'_>,
    battlemaster_lists: &BattlemasterListStore,
    list_id: i32,
) {
    let Ok(list_id_u32) = u32::try_from(list_id) else {
        return;
    };
    if battlemaster_lists.get(list_id_u32).is_none() {
        return;
    }
    let meta = battlemaster_lists.queue_meta_for_like_cpp(list_id_u32);
    let pkt = BattlefieldList {
        battlemaster_guid: ObjectGuid::EMPTY,
        battlemaster_param: 0,
        battlemaster_list_id: list_id,
        min_level: meta.min_level,
        max_level: meta.max_level,
        battlefields: Vec::new(),
        pvp_anywhere: true,
        has_random_win_today: false,
    };
    cx.hub.core.send_packet_realm(&pkt);
}

/// Live `CMSG_REQUEST_BATTLEFIELD_STATUS` -> replay `Active`, `NeedConfirmation`, or `Queued`
/// packets on `CONNECTION_TYPE_REALM` for every occupied queue slot.
pub(crate) fn handle_live_request_battlefield_status_like_cpp(hub: HubRef<'_>) {
    let Some(player_guid) = hub.core.player_guid() else {
        return;
    };
    let now_ms = unix_now_ms_like_cpp();
    let packets: Vec<Vec<u8>> = {
        let state = GLOBAL_BG_MATCHMAKER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let Some(slots) = state.player_slots.get(&player_guid) else {
            return;
        };
        slots
            .iter()
            .map(|slot| {
                if let Some(active_id) = slot.active_instance_id {
                    let arena_faction = match slot.assigned_team {
                        Some(BgTeamLikeCpp::Alliance) => 1,
                        _ => 0,
                    };
                    BattlefieldStatusActive {
                        hdr: make_status_header_like_cpp(player_guid, slot, active_id),
                        map_id: slot.map_id,
                        shutdown_timer: 0,
                        start_timer: 0,
                        arena_faction,
                        left_early: false,
                    }
                    .to_bytes()
                } else if let Some(invited_id) = slot.invited_instance_id {
                    let remaining = slot
                        .invite_expires_ms
                        .unwrap_or(now_ms)
                        .saturating_sub(now_ms)
                        .min(u64::from(u32::MAX)) as u32;
                    BattlefieldStatusNeedConfirmation {
                        hdr: make_status_header_like_cpp(player_guid, slot, invited_id),
                        map_id: slot.map_id,
                        timeout: remaining,
                        role: slot.role,
                    }
                    .to_bytes()
                } else {
                    let wait_time = now_ms
                        .saturating_sub(slot.join_time_ms)
                        .min(u64::from(u32::MAX)) as u32;
                    BattlefieldStatusQueued {
                        hdr: make_status_header_like_cpp(player_guid, slot, 0),
                        average_wait_time: 0,
                        wait_time,
                        unused920: 0,
                        as_group: slot.as_group,
                        eligible_for_matchmaking: true,
                        suspended_queue: false,
                    }
                    .to_bytes()
                }
            })
            .collect()
    };

    for bytes in packets {
        hub.core.send_raw_packet_realm(&bytes);
    }
}

/// Live `CMSG_BATTLEMASTER_JOIN`: enforces Deserter (`26013`), max 3 queues,
/// random/non-random conflict, and duplicate-queue gates (sending
/// `SMSG_BATTLEFIELD_STATUS_FAILED` on rejection), enqueues into `GLOBAL_BG_MATCHMAKER`,
/// emits `SMSG_BATTLEFIELD_STATUS_QUEUED`, and runs immediate match formation.
pub(crate) fn handle_live_battlemaster_join_like_cpp(
    cx: &mut BattlegroundHandlerCxLikeCpp<'_>,
    battlemaster_lists: &BattlemasterListStore,
    queue_ids: &[u64],
    roles: u8,
    join_as_group: bool,
) {
    let Some(player_guid) = cx.hub.shared().core.player_guid() else {
        return;
    };
    let Some(&packed_queue_id) = queue_ids.first() else {
        return;
    };
    let queue_type_id = battleground_queue_type_id_from_packed_like_cpp(packed_queue_id);
    let Some((map_id, min_lvl, max_lvl, cfg)) =
        build_queue_bracket_cfg_like_cpp(battlemaster_lists, packed_queue_id, queue_type_id)
    else {
        return;
    };
    let Some((player_level, team)) = read_player_level_and_team_like_cpp(cx.hub.core) else {
        return;
    };
    let (bracket_id, range_min, range_max) =
        bg_bracket_for_level_like_cpp(player_level, min_lvl, max_lvl);
    let now_secs = unix_now();
    let now_ms = unix_now_ms_like_cpp();

    // C++ `BattleGroundHandler.cpp:117-123`: Deserter check for non-arena battlegrounds.
    if !cfg.is_arena && player_has_bg_aura_like_cpp(cx.hub.core, SPELL_BG_DESERTER_LIKE_CPP) {
        let failed = BattlefieldStatusFailed {
            ticket: make_ticket_like_cpp(player_guid, 0, now_secs),
            queue_id: packed_queue_id,
            reason: bg_join_result::ERR_GROUP_JOIN_BATTLEGROUND_DESERTERS,
            client_id: player_guid,
        };
        cx.hub.core.send_packet_realm(&failed);
        return;
    }

    let is_random = u32::from(queue_type_id.battlemaster_list_id) == BATTLEGROUND_RB_LIKE_CPP;

    let (result_pkt, tick_deliveries, installed_slot): (
        Vec<u8>,
        Vec<BgTickDeliveryLikeCpp>,
        Option<PlayerBattlegroundQueueSlotLikeCpp>,
    ) = {
        let mut state = GLOBAL_BG_MATCHMAKER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let existing = state.player_slots.get(&player_guid);
        let fail_reason = if existing
            .is_some_and(|list| list.iter().any(|s| s.packed_queue_id == packed_queue_id))
        {
            Some(bg_join_result::ERR_BATTLEGROUND_DUPE_QUEUE)
        } else if !is_random
            && existing.is_some_and(|list| {
                list.iter().any(|s| {
                    u32::from(s.queue_type_id.battlemaster_list_id) == BATTLEGROUND_RB_LIKE_CPP
                })
            })
        {
            Some(bg_join_result::ERR_IN_RANDOM_BG)
        } else if is_random
            && existing.is_some_and(|list| {
                list.iter().any(|s| {
                    u32::from(s.queue_type_id.battlemaster_list_id) != BATTLEGROUND_RB_LIKE_CPP
                })
            })
        {
            Some(bg_join_result::ERR_IN_NON_RANDOM_BG)
        } else if state.allocate_free_slot_like_cpp(player_guid).is_none() {
            Some(bg_join_result::ERR_BATTLEGROUND_TOO_MANY_QUEUES)
        } else {
            None
        };

        if let Some(reason) = fail_reason {
            let failed = BattlefieldStatusFailed {
                ticket: make_ticket_like_cpp(player_guid, 0, now_secs),
                queue_id: packed_queue_id,
                reason,
                client_id: player_guid,
            };
            (failed.to_bytes(), Vec::new(), None)
        } else {
            let slot_idx = state
                .allocate_free_slot_like_cpp(player_guid)
                .expect("free slot verified above");
            let enqueued = state.matchmaker.enqueue_group_like_cpp(
                map_id,
                packed_queue_id,
                bracket_id,
                team,
                vec![player_guid],
                now_ms,
                false,
                0,
            );
            if enqueued.is_none() {
                let failed = BattlefieldStatusFailed {
                    ticket: make_ticket_like_cpp(player_guid, slot_idx, now_secs),
                    queue_id: packed_queue_id,
                    reason: bg_join_result::ERR_BATTLEGROUND_DUPE_QUEUE,
                    client_id: player_guid,
                };
                (failed.to_bytes(), Vec::new(), None)
            } else {
                state
                    .active_queues
                    .insert((packed_queue_id, bracket_id), cfg);
                let live_slot = PlayerBgLiveQueueSlotLikeCpp {
                    slot: slot_idx,
                    packed_queue_id,
                    queue_type_id,
                    bracket_id,
                    map_id,
                    range_min,
                    range_max,
                    join_time_secs: now_secs,
                    join_time_ms: now_ms,
                    as_group: join_as_group,
                    role: roles,
                    invited_instance_id: None,
                    invite_expires_ms: None,
                    active_instance_id: None,
                    assigned_team: None,
                };
                let queued_pkt = BattlefieldStatusQueued {
                    hdr: make_status_header_like_cpp(player_guid, &live_slot, 0),
                    average_wait_time: 0,
                    wait_time: 0,
                    unused920: 0,
                    as_group: join_as_group,
                    eligible_for_matchmaking: true,
                    suspended_queue: false,
                };
                state
                    .player_slots
                    .entry(player_guid)
                    .or_default()
                    .push(live_slot);

                let outcome = state
                    .matchmaker
                    .update_queue_like_cpp(cfg, bracket_id, now_ms);
                let mut deliveries = Vec::new();
                state.apply_tick_outcome_like_cpp(
                    packed_queue_id,
                    outcome,
                    now_ms,
                    &mut deliveries,
                );
                let invited_guid = state
                    .player_slots
                    .get(&player_guid)
                    .and_then(|list| list.iter().find(|s| s.slot == slot_idx))
                    .and_then(|s| s.invited_instance_id)
                    .unwrap_or(0);
                (
                    queued_pkt.to_bytes(),
                    deliveries,
                    Some(PlayerBattlegroundQueueSlotLikeCpp {
                        slot: slot_idx,
                        queue_type_id,
                        invited_instance_guid: invited_guid,
                    }),
                )
            }
        }
    };

    if let Some(slot) = installed_slot {
        let _ = cx.hub.core.with_owned_player_mut_like_cpp(|player| {
            player.install_battleground_queue_slot_like_cpp(slot);
        });
    }
    cx.hub.core.send_raw_packet_realm(&result_pkt);
    deliver_bg_realm_packets_like_cpp(cx.hub.core, player_guid, tick_deliveries);
}

/// Live `CMSG_BATTLEMASTER_JOIN_ARENA`: enqueues the leader's group into rated arena
/// matchmaking on `GLOBAL_BG_MATCHMAKER` and sends `SMSG_BATTLEFIELD_STATUS_QUEUED`.
pub(crate) fn handle_live_battlemaster_join_arena_like_cpp(
    cx: &mut BattlegroundHandlerCxLikeCpp<'_>,
    battlemaster_lists: &BattlemasterListStore,
    roles: u8,
    arena_type: u8,
    group_guid: u64,
) {
    let Some(player_guid) = cx.hub.shared().core.player_guid() else {
        return;
    };
    let members: Vec<ObjectGuid> = cx
        .hub
        .core
        .xp_gain_access_like_cpp(cx.hub.catalogs, cx.hub.config)
        .group_members_for_player_like_cpp(group_guid, player_guid)
        .unwrap_or_else(|| vec![player_guid]);
    let queue_type_id = PlayerBattlegroundQueueTypeIdLikeCpp {
        battlemaster_list_id: BATTLEGROUND_AA_LIKE_CPP as u16,
        queue_type: 1,
        rated: true,
        team_size: arena_type,
    };
    let packed_queue_id = pack_battleground_queue_id_like_cpp(queue_type_id);
    let Some((map_id, min_lvl, max_lvl, cfg)) =
        build_queue_bracket_cfg_like_cpp(battlemaster_lists, packed_queue_id, queue_type_id)
    else {
        return;
    };
    let Some((player_level, team)) = read_player_level_and_team_like_cpp(cx.hub.core) else {
        return;
    };
    let (bracket_id, range_min, range_max) =
        bg_bracket_for_level_like_cpp(player_level, min_lvl, max_lvl);
    let now_secs = unix_now();
    let now_ms = unix_now_ms_like_cpp();

    let (member_deliveries, tick_deliveries, local_slot): (
        Vec<BgTickDeliveryLikeCpp>,
        Vec<BgTickDeliveryLikeCpp>,
        Option<PlayerBattlegroundQueueSlotLikeCpp>,
    ) = {
        let mut state = GLOBAL_BG_MATCHMAKER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let mut assigned_slots = Vec::with_capacity(members.len());
        for &m in &members {
            let Some(slot_idx) = state.allocate_free_slot_like_cpp(m) else {
                let failed = BattlefieldStatusFailed {
                    ticket: make_ticket_like_cpp(m, 0, now_secs),
                    queue_id: packed_queue_id,
                    reason: bg_join_result::ERR_BATTLEGROUND_TOO_MANY_QUEUES,
                    client_id: m,
                };
                drop(state);
                cx.hub.core.send_packet_realm(&failed);
                return;
            };
            assigned_slots.push((m, slot_idx));
        }

        if state
            .matchmaker
            .enqueue_group_like_cpp(
                map_id,
                packed_queue_id,
                bracket_id,
                team,
                members.clone(),
                now_ms,
                true,
                u32::from(crate::ARENA_START_MMR_LIKE_CPP),
            )
            .is_none()
        {
            let failed = BattlefieldStatusFailed {
                ticket: make_ticket_like_cpp(player_guid, 0, now_secs),
                queue_id: packed_queue_id,
                reason: bg_join_result::ERR_BATTLEGROUND_DUPE_QUEUE,
                client_id: player_guid,
            };
            drop(state);
            cx.hub.core.send_packet_realm(&failed);
            return;
        }

        state
            .active_queues
            .insert((packed_queue_id, bracket_id), cfg);
        let mut queued_deliveries = Vec::with_capacity(assigned_slots.len());
        let mut local_slot_opt = None;
        for (member_guid, slot_idx) in assigned_slots {
            let live_slot = PlayerBgLiveQueueSlotLikeCpp {
                slot: slot_idx,
                packed_queue_id,
                queue_type_id,
                bracket_id,
                map_id,
                range_min,
                range_max,
                join_time_secs: now_secs,
                join_time_ms: now_ms,
                as_group: true,
                role: roles,
                invited_instance_id: None,
                invite_expires_ms: None,
                active_instance_id: None,
                assigned_team: None,
            };
            let pkt = BattlefieldStatusQueued {
                hdr: make_status_header_like_cpp(member_guid, &live_slot, 0),
                average_wait_time: 0,
                wait_time: 0,
                unused920: 0,
                as_group: true,
                eligible_for_matchmaking: true,
                suspended_queue: false,
            };
            queued_deliveries.push(BgTickDeliveryLikeCpp {
                recipient_guid: member_guid,
                packet_bytes: pkt.to_bytes(),
            });
            state
                .player_slots
                .entry(member_guid)
                .or_default()
                .push(live_slot);
            if member_guid == player_guid {
                local_slot_opt = Some(slot_idx);
            }
        }
        let outcome = state
            .matchmaker
            .update_queue_like_cpp(cfg, bracket_id, now_ms);
        let mut tick_deliv = Vec::new();
        state.apply_tick_outcome_like_cpp(packed_queue_id, outcome, now_ms, &mut tick_deliv);
        let local_player_slot = local_slot_opt.map(|slot_idx| {
            let invited = state
                .player_slots
                .get(&player_guid)
                .and_then(|list| list.iter().find(|s| s.slot == slot_idx))
                .and_then(|s| s.invited_instance_id)
                .unwrap_or(0);
            PlayerBattlegroundQueueSlotLikeCpp {
                slot: slot_idx,
                queue_type_id,
                invited_instance_guid: invited,
            }
        });
        (queued_deliveries, tick_deliv, local_player_slot)
    };

    if let Some(slot) = local_slot {
        let _ = cx.hub.core.with_owned_player_mut_like_cpp(|player| {
            player.install_battleground_queue_slot_like_cpp(slot);
        });
    }
    deliver_bg_realm_packets_like_cpp(cx.hub.core, player_guid, member_deliveries);
    deliver_bg_realm_packets_like_cpp(cx.hub.core, player_guid, tick_deliveries);
}

/// Exposed for deterministic tests that advance virtual time past `INVITATION_REMIND_TIME` (20s)
/// or `INVITE_ACCEPT_WAIT_TIME` (90s).
pub fn bg_invite_accept_wait_time_ms_like_cpp() -> u64 {
    BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP
}
