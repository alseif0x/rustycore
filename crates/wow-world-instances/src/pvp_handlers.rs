// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Battleground PvP scoreboard (`CMSG_PVP_LOG_DATA`) and AFK reporting
//! (`CMSG_REPORT_PVP_PLAYER_AFK`) handlers (Part-2 Wave P2.3 / #48).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Handlers/BattleGroundHandler.cpp:256-269` (`WorldSession::HandlePVPLogDataOpcode`)
//! - `Handlers/BattleGroundHandler.cpp:617-629` (`WorldSession::HandleReportPvPAFK`)
//! - `Entities/Player/Player.cpp` (`Player::ReportedAfkBy`)

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use tracing::{debug, warn};
use wow_core::ObjectGuid;
use wow_packet::packets::misc::BattlefieldLeave;
use wow_packet::packets::pvp_log::{
    PvpLogDataRequest, PvpMatchPlayerStatistics, PvpMatchStatistics, PvpMatchStatisticsMessage,
    ReportPvpPlayerAfk, ReportPvpPlayerAfkResult, ReportPvpPlayerAfkResultCode,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::directory::{
    PlayerCreatureTextRecipientLikeCpp, online_who_players_from_core_like_cpp,
    send_online_packet_from_core_like_cpp,
};
use wow_world_core::session::{SessionCore, SharedCanonicalMapManager};

use crate::area_spirit_healer::AreaSpiritHealerDeliveryLikeCpp;
use crate::battleground_handlers::BattlegroundHandlerCxLikeCpp;
use crate::bg_world_states::{
    apply_simple_player_aura_like_cpp, remove_simple_player_aura_like_cpp,
};

/// C++ `SPELL_BG_IDLE` (`Player.cpp:22975, 22982`, 60-second warning debuff).
pub const SPELL_BG_IDLE_LIKE_CPP: i32 = 43_680;
/// C++ `SPELL_AURA_PLAYER_INACTIVE` (`Battleground.h:112`, 5-minute honor/mark denial).
pub const SPELL_BG_INACTIVE_LIKE_CPP: i32 = 43_681;
/// C++ `CONFIG_BATTLEGROUND_REPORT_AFK` default threshold (`Player.cpp:22979`).
pub const BG_AFK_REPORT_THRESHOLD_LIKE_CPP: usize = 3;
/// C++ `Player::CanReportAfkDueToLimit` (`Player.cpp:22955`: max 15 reports per 5m).
pub const BG_AFK_REPORTER_LIMIT_LIKE_CPP: usize = 15;
/// C++ Idle debuff duration before promoting to Inactive (`60_000 ms`).
pub const BG_AFK_IDLE_DURATION_MS_LIKE_CPP: u32 = 60_000;
/// C++ Inactive debuff duration (`300_000 ms`, 5 minutes).
pub const BG_AFK_INACTIVE_DURATION_MS_LIKE_CPP: i32 = 300_000;

/// Known WotLK 3.4.3 non-arena Battleground map IDs (WSG, AB, AV, EotS, SotA, IoC).
const BATTLEGROUND_MAP_IDS_LIKE_CPP: &[u16] = &[30, 489, 529, 566, 607, 628];

/// Known WotLK 3.4.3 Arena map IDs (Nagrand, Blade's Edge, Ruins of Lordaeron, Dalaran, Ring of Valor).
const ARENA_MAP_IDS_LIKE_CPP: &[u16] = &[559, 562, 572, 617, 618];

/// Tracks per-battleground-instance AFK reports (`(map_id, instance_id, offender) -> set of reporters`)
/// and active Idle (`43680`) -> Inactive (`43681`) promotion countdowns.
#[derive(Debug, Default)]
struct BgAfkReportTracker {
    offender_reporters: HashMap<(u16, u32, ObjectGuid), HashSet<ObjectGuid>>,
    reporter_targets: HashMap<(u16, u32, ObjectGuid), HashSet<ObjectGuid>>,
    idle_countdowns_ms: HashMap<(u16, u32, ObjectGuid), u32>,
}

impl BgAfkReportTracker {
    fn record_report(
        &mut self,
        map_id: u16,
        instance_id: u32,
        reporter: ObjectGuid,
        offender: ObjectGuid,
    ) -> (ReportPvpPlayerAfkResultCode, u8, u8, bool) {
        let reporter_set = self
            .reporter_targets
            .entry((map_id, instance_id, reporter))
            .or_default();
        if reporter_set.len() >= BG_AFK_REPORTER_LIMIT_LIKE_CPP && !reporter_set.contains(&offender)
        {
            let marks = self
                .offender_reporters
                .get(&(map_id, instance_id, offender))
                .map_or(0, |s| s.len().min(usize::from(u8::MAX)) as u8);
            return (
                ReportPvpPlayerAfkResultCode::GenericFailure,
                marks,
                reporter_set.len().min(usize::from(u8::MAX)) as u8,
                false,
            );
        }

        let offender_set = self
            .offender_reporters
            .entry((map_id, instance_id, offender))
            .or_default();
        let inserted = offender_set.insert(reporter);
        let mut triggered_idle = false;
        let black_marks = if inserted && offender_set.len() >= BG_AFK_REPORT_THRESHOLD_LIKE_CPP {
            // C++ `Player::ReportedAfkBy` (`Player.cpp:22979-22986`): apply Idle (43680)
            // and clear the offender's reporter set.
            offender_set.clear();
            triggered_idle = true;
            self.idle_countdowns_ms.insert(
                (map_id, instance_id, offender),
                BG_AFK_IDLE_DURATION_MS_LIKE_CPP,
            );
            0
        } else {
            offender_set.len().min(usize::from(u8::MAX)) as u8
        };

        if inserted {
            reporter_set.insert(offender);
        }
        let reported_count = reporter_set.len().min(usize::from(u8::MAX)) as u8;
        let code = if inserted {
            ReportPvpPlayerAfkResultCode::Success
        } else {
            ReportPvpPlayerAfkResultCode::GenericFailure
        };
        (code, black_marks, reported_count, triggered_idle)
    }
}

static BG_AFK_REPORTS: LazyLock<Mutex<BgAfkReportTracker>> =
    LazyLock::new(|| Mutex::new(BgAfkReportTracker::default()));

/// Reset all tracked BG AFK reports and Idle timers (for deterministic tests).
pub fn reset_bg_afk_reports_for_tests_like_cpp() {
    if let Ok(mut tracker) = BG_AFK_REPORTS.lock() {
        tracker.offender_reporters.clear();
        tracker.reporter_targets.clear();
        tracker.idle_countdowns_ms.clear();
    }
}

/// Remove Idle (`43680`) and cancel its Inactive (`43681`) promotion countdown when the player
/// actively engages in PvP combat or battleground objectives (`Battleground::UpdateAfkReport`).
pub fn clear_bg_afk_idle_from_core_like_cpp(core: &SessionCore, player_guid: ObjectGuid) -> bool {
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    if let Ok(mut tracker) = BG_AFK_REPORTS.lock() {
        tracker
            .idle_countdowns_ms
            .remove(&(map_id, instance_id, player_guid));
    }
    let removed_bytes = core
        .mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
            remove_simple_player_aura_like_cpp(player, SPELL_BG_IDLE_LIKE_CPP)
        })
        .flatten();
    if let Some(bytes) = removed_bytes {
        if core.player_guid() == Some(player_guid) {
            core.send_raw_packet(&bytes);
        } else {
            let _ = send_online_packet_from_core_like_cpp(core, player_guid, bytes);
        }
        return true;
    }
    false
}

/// Strip both Idle (`43680`) and Inactive (`43681`) debuffs when leaving a Battleground.
pub fn clear_bg_afk_debuffs_on_leave_from_core_like_cpp(
    core: &SessionCore,
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
) {
    if let Ok(mut tracker) = BG_AFK_REPORTS.lock() {
        tracker
            .idle_countdowns_ms
            .remove(&(map_id, instance_id, player_guid));
        tracker
            .offender_reporters
            .remove(&(map_id, instance_id, player_guid));
    }
    let removed = core
        .mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
            let mut pkts = Vec::new();
            for spell_id in [SPELL_BG_IDLE_LIKE_CPP, SPELL_BG_INACTIVE_LIKE_CPP] {
                if let Some(bytes) = remove_simple_player_aura_like_cpp(player, spell_id) {
                    pkts.push(bytes);
                }
            }
            pkts
        })
        .unwrap_or_default();
    for bytes in removed {
        if core.player_guid() == Some(player_guid) {
            core.send_raw_packet(&bytes);
        } else {
            let _ = send_online_packet_from_core_like_cpp(core, player_guid, bytes);
        }
    }
}

/// Advance active BG Idle (`43680`) 60-second countdowns; any player still carrying Idle when
/// the timer expires is promoted to `SPELL_AURA_PLAYER_INACTIVE` (`43681`, 5 min) strictly
/// outside `BG_AFK_REPORTS` and `MapManager` locks.
pub fn tick_bg_afk_debuffs_on_manager_like_cpp(
    diff_ms: u32,
    manager: &SharedCanonicalMapManager,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<AreaSpiritHealerDeliveryLikeCpp>,
) -> usize {
    tick_bg_afk_debuffs_on_manager_lazy_like_cpp(diff_ms, manager, &mut || recipients, deliveries)
}

/// Lazy-recipient variant of [`tick_bg_afk_debuffs_on_manager_like_cpp`].
pub fn tick_bg_afk_debuffs_on_manager_lazy_like_cpp<'a>(
    diff_ms: u32,
    manager: &SharedCanonicalMapManager,
    get_recipients: &mut dyn FnMut() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<AreaSpiritHealerDeliveryLikeCpp>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let expired: Vec<(u16, u32, ObjectGuid)> = {
        let Ok(mut tracker) = BG_AFK_REPORTS.lock() else {
            return 0;
        };
        let mut due = Vec::new();
        for (&key, rem) in &mut tracker.idle_countdowns_ms {
            if diff_ms >= *rem {
                due.push(key);
            } else {
                *rem -= diff_ms;
            }
        }
        for key in &due {
            tracker.idle_countdowns_ms.remove(key);
        }
        due
    };
    if expired.is_empty() {
        return 0;
    }

    let mut pending_packets: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    let mut promoted = 0usize;
    if let Ok(mut map_guard) = manager.lock() {
        for (map_id, instance_id, player_guid) in expired {
            let Some(entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            let Some(player) = entry.map_mut().get_typed_player_mut(player_guid) else {
                continue;
            };
            let has_idle = player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_BG_IDLE_LIKE_CPP);
            if !has_idle {
                continue;
            }
            if let Some(rem_bytes) =
                remove_simple_player_aura_like_cpp(player, SPELL_BG_IDLE_LIKE_CPP)
            {
                pending_packets.push((player_guid, rem_bytes));
            }
            let add_bytes = apply_simple_player_aura_like_cpp(
                player,
                SPELL_BG_INACTIVE_LIKE_CPP,
                player_guid,
                BG_AFK_INACTIVE_DURATION_MS_LIKE_CPP,
                false,
            );
            pending_packets.push((player_guid, add_bytes));
            promoted += 1;
        }
    }
    if !pending_packets.is_empty() {
        let recipients = get_recipients();
        for (target_guid, packet_bytes) in pending_packets {
            if let Some(r) = recipients.iter().find(|r| r.guid == target_guid) {
                deliveries.push(AreaSpiritHealerDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration.clone(),
                    packet_bytes,
                });
            }
        }
    }
    promoted
}

/// Whether `map_id` is a WotLK 3.4.3 Arena map (`559, 562, 572, 617, 618`).
#[must_use]
pub fn is_arena_map_like_cpp(map_id: u16) -> bool {
    ARENA_MAP_IDS_LIKE_CPP.contains(&map_id)
}

/// Whether `map_id` is any Battleground or Arena map.
#[must_use]
pub fn is_battleground_or_arena_map_like_cpp(map_id: u16) -> bool {
    BATTLEGROUND_MAP_IDS_LIKE_CPP.contains(&map_id) || ARENA_MAP_IDS_LIKE_CPP.contains(&map_id)
}

/// Whether `map_id` is a non-arena battleground map (eligible for live `CMSG_PVP_LOG_DATA`).
#[must_use]
pub fn is_non_arena_battleground_map_like_cpp(map_id: u16) -> bool {
    BATTLEGROUND_MAP_IDS_LIKE_CPP.contains(&map_id) && !ARENA_MAP_IDS_LIKE_CPP.contains(&map_id)
}

fn race_faction_slot(race: u8) -> u8 {
    // 0 = Horde, 1 = Alliance in `PVPMatchPlayerStatistics::Faction`.
    match race {
        1 | 3 | 4 | 7 | 11 => 1,
        _ => 0,
    }
}

impl<'a> BattlegroundHandlerCxLikeCpp<'a> {
    /// `CMSG_PVP_LOG_DATA` (`0x317F`, `BattleGroundHandler.cpp:256-269`).
    pub async fn handle_pvp_log_data(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = PvpLogDataRequest::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "PvpLogDataRequest parse failed: {error}"
            );
            return;
        }
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let online = online_who_players_from_core_like_cpp(self.hub.shared().core);
        let Some(me) = online.iter().find(|p| p.guid == player_guid) else {
            return;
        };
        // C++ `BattleGroundHandler.cpp:265`: silent if not in a battleground, or if in an
        // arena before `STATUS_WAIT_LEAVE` (`EndBattleground`).
        let allowed_arena = is_arena_map_like_cpp(me.map_id)
            && crate::bg_match_runtime::bg_runtime_match_snapshot_like_cpp(
                me.map_id,
                me.instance_id,
            )
            .is_some_and(|snap| snap.status == crate::BgMatchStatusLikeCpp::WaitLeave);
        if !is_non_arena_battleground_map_like_cpp(me.map_id) && !allowed_arena {
            return;
        }

        let mut player_count = [0i8; 2];
        let mut statistics = Vec::new();
        for participant in online
            .iter()
            .filter(|p| p.is_in_world && p.map_id == me.map_id && p.instance_id == me.instance_id)
        {
            let score = crate::bg_match_tracker::bg_match_player_score_snapshot_like_cpp(
                me.map_id,
                me.instance_id,
                participant.guid,
            );
            // C++ `Battleground::BuildPvPLogDataPacket`: prefer assigned BG team
            // (`score.team` from `Battleground::AddPlayer`) over race faction.
            let faction = match score.team {
                Some(crate::BgTeamLikeCpp::Alliance) => 1,
                Some(crate::BgTeamLikeCpp::Horde) => 0,
                None => race_faction_slot(participant.race),
            };
            let slot = usize::from(faction);
            player_count[slot] = player_count[slot].saturating_add(1);
            statistics.push(PvpMatchPlayerStatistics {
                player_guid: participant.guid,
                kills: score.killing_blows,
                damage_done: score.damage_done,
                healing_done: score.healing_done,
                stats: score.to_pvp_match_stats_like_cpp(),
                primary_talent_tree: 0,
                sex: participant.sex as i8,
                race: i32::from(participant.race),
                class: i32::from(participant.class),
                creature_id: 0,
                honor_level: 0,
                role: 0,
                faction,
                is_in_world: participant.is_in_world,
                honor: Some(score.to_pvp_match_honor_data_like_cpp()),
                pre_match_rating: None,
                rating_change: None,
                pre_match_mmr: None,
                mmr_change: None,
                post_match_mmr: None,
            });
        }

        self.hub
            .shared()
            .core
            .send_packet_realm(&PvpMatchStatisticsMessage {
                data: PvpMatchStatistics {
                    ratings: None,
                    statistics,
                    player_count,
                },
            });
    }

    /// `CMSG_REPORT_PVP_PLAYER_AFK` (`0x34F4`, `BattleGroundHandler.cpp:617-629`).
    pub async fn handle_report_pvp_player_afk(&mut self, mut pkt: WorldPacket) {
        let req = match ReportPvpPlayerAfk::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "ReportPvpPlayerAfk parse failed: {error}"
                );
                return;
            }
        };
        let Some(reporter_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let online = online_who_players_from_core_like_cpp(self.hub.shared().core);
        let Some(reporter) = online.iter().find(|p| p.guid == reporter_guid) else {
            return;
        };
        let Some(offender) = online.iter().find(|p| p.guid == req.offender) else {
            debug!(
                reporter = %reporter_guid,
                offender = %req.offender,
                "ReportPvpPlayerAfk: offender not found online"
            );
            return;
        };

        // C++ `Player::ReportedAfkBy` (`Player.cpp:22962-22991`): both must be in the same
        // in-progress non-arena battleground, same faction, cannot report oneself, and the
        // offender must not already carry Idle (43680) or Inactive (43681).
        let match_in_progress = crate::bg_match_runtime::bg_runtime_match_snapshot_like_cpp(
            reporter.map_id,
            reporter.instance_id,
        )
        .is_none_or(|snap| snap.status == crate::BgMatchStatusLikeCpp::InProgress);
        let offender_already_debuffed = self
            .hub
            .shared()
            .core
            .mutate_canonical_player_by_guid_like_cpp(req.offender, |p| {
                p.unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| {
                        a.spell_id == SPELL_BG_IDLE_LIKE_CPP
                            || a.spell_id == SPELL_BG_INACTIVE_LIKE_CPP
                    })
            })
            .unwrap_or(false);
        let valid_same_bg = reporter_guid != req.offender
            && is_non_arena_battleground_map_like_cpp(reporter.map_id)
            && match_in_progress
            && !offender_already_debuffed
            && reporter.map_id == offender.map_id
            && reporter.instance_id == offender.instance_id
            && race_faction_slot(reporter.race) == race_faction_slot(offender.race);

        let (result, num_black_marks_on_offender, num_players_i_have_reported, triggered_idle) =
            if valid_same_bg {
                let mut tracker = BG_AFK_REPORTS
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                tracker.record_report(
                    reporter.map_id,
                    reporter.instance_id,
                    reporter_guid,
                    req.offender,
                )
            } else {
                (ReportPvpPlayerAfkResultCode::GenericFailure, 0, 0, false)
            };

        if triggered_idle
            && let Some(aura_bytes) = self
                .hub
                .shared()
                .core
                .mutate_canonical_player_by_guid_like_cpp(req.offender, |player| {
                    apply_simple_player_aura_like_cpp(
                        player,
                        SPELL_BG_IDLE_LIKE_CPP,
                        req.offender,
                        BG_AFK_IDLE_DURATION_MS_LIKE_CPP as i32,
                        false,
                    )
                })
        {
            let _ = send_online_packet_from_core_like_cpp(
                self.hub.shared().core,
                req.offender,
                aura_bytes,
            );
        }

        self.hub
            .shared()
            .core
            .send_packet(&ReportPvpPlayerAfkResult {
                offender: req.offender,
                result: result as u8,
                num_black_marks_on_offender,
                num_players_i_have_reported,
            });
    }

    /// CMSG_BATTLEFIELD_LEAVE — player asks to leave the current battleground.
    pub async fn handle_battlefield_leave(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = BattlefieldLeave::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "BattlefieldLeave parse failed: {error}"
            );
            return;
        }

        let in_bg = self
            .hub
            .shared()
            .player_in_represented_battleground_like_cpp();
        if self.hub.shared().resolved_in_combat_like_cpp() != Some(false)
            && in_bg
            && !self
                .hub
                .shared()
                .represented_battleground_status_is_wait_leave_like_cpp()
        {
            return;
        }

        // C++ `Battleground::RemovePlayerAtLeave` (`Battleground.cpp:864-866`):
        // run `Unit::AtEndOfEncounter(EncounterType::Battleground)` + `LeaveArenaOrBattleground`.
        if in_bg {
            wow_world_core::session::apply_battleground_leave_encounter_cleanup_like_cpp(
                self.hub.shared(),
            );
        }

        #[cfg(any(test, feature = "test-fixtures"))]
        {
            self.hub
                .fixtures
                .battleground
                .represented_battleground_leave_requests_like_cpp = self
                .hub
                .fixtures
                .battleground
                .represented_battleground_leave_requests_like_cpp
                .saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_arena_battleground_map_classification_excludes_arenas_and_open_world() {
        assert!(is_non_arena_battleground_map_like_cpp(489)); // Warsong Gulch
        assert!(is_non_arena_battleground_map_like_cpp(529)); // Arathi Basin
        assert!(is_non_arena_battleground_map_like_cpp(30)); // Alterac Valley
        assert!(!is_non_arena_battleground_map_like_cpp(559)); // Nagrand Arena
        assert!(!is_non_arena_battleground_map_like_cpp(0)); // Eastern Kingdoms
    }

    #[test]
    fn bg_afk_report_tracker_deduplicates_reports_and_counts_marks() {
        let mut tracker = BgAfkReportTracker::default();
        let r1 = ObjectGuid::create_player(0, 1);
        let r2 = ObjectGuid::create_player(0, 2);
        let offender = ObjectGuid::create_player(0, 99);

        let (c1, marks1, rep1, idle1) = tracker.record_report(489, 10, r1, offender);
        assert_eq!(c1, ReportPvpPlayerAfkResultCode::Success);
        assert_eq!(marks1, 1);
        assert_eq!(rep1, 1);
        assert!(!idle1);

        // Duplicate report by same reporter fails with GenericFailure without inflating counts.
        let (c2, marks2, rep2, idle2) = tracker.record_report(489, 10, r1, offender);
        assert_eq!(c2, ReportPvpPlayerAfkResultCode::GenericFailure);
        assert_eq!(marks2, 1);
        assert_eq!(rep2, 1);
        assert!(!idle2);

        // Second distinct reporter increments black marks on offender.
        let (c3, marks3, rep3, idle3) = tracker.record_report(489, 10, r2, offender);
        assert_eq!(c3, ReportPvpPlayerAfkResultCode::Success);
        assert_eq!(marks3, 2);
        assert_eq!(rep3, 1);
        assert!(!idle3);

        // Third distinct reporter triggers Idle (43680) and resets offender's marks (`Player.cpp:22983`).
        let r3 = ObjectGuid::create_player(0, 3);
        let (c4, marks4, rep4, idle4) = tracker.record_report(489, 10, r3, offender);
        assert_eq!(c4, ReportPvpPlayerAfkResultCode::Success);
        assert_eq!(marks4, 0);
        assert_eq!(rep4, 1);
        assert!(idle4);
    }
}
