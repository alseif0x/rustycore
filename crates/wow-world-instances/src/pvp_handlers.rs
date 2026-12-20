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
    PvpLogDataRequest, PvpMatchPlayerStatistics, PvpMatchStatistics,
    PvpMatchStatisticsMessage, ReportPvpPlayerAfk, ReportPvpPlayerAfkResult,
    ReportPvpPlayerAfkResultCode,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::directory::online_who_players_from_core_like_cpp;

use crate::battleground_handlers::BattlegroundHandlerCxLikeCpp;

/// Known WotLK 3.4.3 non-arena Battleground map IDs (WSG, AB, AV, EotS, SotA, IoC).
const BATTLEGROUND_MAP_IDS_LIKE_CPP: &[u16] = &[30, 489, 529, 566, 607, 628];

/// Known WotLK 3.4.3 Arena map IDs (Nagrand, Blade's Edge, Ruins of Lordaeron, Dalaran, Ring of Valor).
const ARENA_MAP_IDS_LIKE_CPP: &[u16] = &[559, 562, 572, 617, 618];

/// Tracks per-battleground-instance AFK reports (`(map_id, instance_id, offender) -> set of reporters`).
#[derive(Debug, Default)]
struct BgAfkReportTracker {
    offender_reporters: HashMap<(u16, u32, ObjectGuid), HashSet<ObjectGuid>>,
    reporter_targets: HashMap<(u16, u32, ObjectGuid), HashSet<ObjectGuid>>,
}

impl BgAfkReportTracker {
    fn record_report(
        &mut self,
        map_id: u16,
        instance_id: u32,
        reporter: ObjectGuid,
        offender: ObjectGuid,
    ) -> (ReportPvpPlayerAfkResultCode, u8, u8) {
        let offender_set = self
            .offender_reporters
            .entry((map_id, instance_id, offender))
            .or_default();
        let inserted = offender_set.insert(reporter);
        let black_marks = offender_set.len().min(usize::from(u8::MAX)) as u8;

        let reporter_set = self
            .reporter_targets
            .entry((map_id, instance_id, reporter))
            .or_default();
        if inserted {
            reporter_set.insert(offender);
        }
        let reported_count = reporter_set.len().min(usize::from(u8::MAX)) as u8;
        let code = if inserted {
            ReportPvpPlayerAfkResultCode::Success
        } else {
            ReportPvpPlayerAfkResultCode::GenericFailure
        };
        (code, black_marks, reported_count)
    }
}

static BG_AFK_REPORTS: LazyLock<Mutex<BgAfkReportTracker>> =
    LazyLock::new(|| Mutex::new(BgAfkReportTracker::default()));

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

        // C++ `Player::ReportedAfkBy`: both must be in the same non-arena battleground,
        // same faction, and cannot report oneself.
        let valid_same_bg = reporter_guid != req.offender
            && is_non_arena_battleground_map_like_cpp(reporter.map_id)
            && reporter.map_id == offender.map_id
            && reporter.instance_id == offender.instance_id
            && race_faction_slot(reporter.race) == race_faction_slot(offender.race);

        let (result, num_black_marks_on_offender, num_players_i_have_reported) = if valid_same_bg {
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
            (ReportPvpPlayerAfkResultCode::GenericFailure, 0, 0)
        };

        self.hub.shared().core.send_packet(&ReportPvpPlayerAfkResult {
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

        let (c1, marks1, rep1) = tracker.record_report(489, 10, r1, offender);
        assert_eq!(c1, ReportPvpPlayerAfkResultCode::Success);
        assert_eq!(marks1, 1);
        assert_eq!(rep1, 1);

        // Duplicate report by same reporter fails with GenericFailure without inflating counts.
        let (c2, marks2, rep2) = tracker.record_report(489, 10, r1, offender);
        assert_eq!(c2, ReportPvpPlayerAfkResultCode::GenericFailure);
        assert_eq!(marks2, 1);
        assert_eq!(rep2, 1);

        // Second distinct reporter increments black marks on offender.
        let (c3, marks3, rep3) = tracker.record_report(489, 10, r2, offender);
        assert_eq!(c3, ReportPvpPlayerAfkResultCode::Success);
        assert_eq!(marks3, 2);
        assert_eq!(rep3, 1);
    }
}
