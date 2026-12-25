// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scheduled daily Random BG reset (`World::ResetRandomBG`, `World.cpp:3761-3774`) and
//! weekly Currency / Arena Team reset (`World::ResetCurrencyWeekCap`, `Player::ResetCurrencyWeekCap`,
//! `ArenaTeam::FinishWeek`, `World.cpp:3735-3745`, `Player.cpp:7123-7143`, `ArenaTeam.cpp:777-795`,
//! Wave P2.224 / `#48`).

use std::sync::{Arc, Mutex};

use tracing::warn;
use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::battleground_status::{ArenaTeamStats, ResetWeeklyCurrency};
use wow_persistence::{
    ArenaTeamMemberPersistRowLikeCpp, ArenaTeamPersistRowLikeCpp,
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
};
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_instances::ArenaTeamRegistryLikeCpp;

/// Summary of one `World::ResetRandomBG` daily execution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DailyRandomBgResetSummaryLikeCpp {
    pub db_committed: bool,
    pub online_players_cleared: usize,
}

/// Summary of one `World::ResetCurrencyWeekCap` + `ArenaTeam::FinishWeek` weekly execution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WeeklyCurrencyAndArenaResetSummaryLikeCpp {
    pub currency_db_committed: bool,
    pub arena_db_committed: bool,
    pub online_players_notified: usize,
    pub currencies_zeroed: usize,
    pub arena_teams_reset: usize,
    pub legacy_arena_points_awarded: usize,
    /// Serialized `CONNECTION_TYPE_REALM` packets (`SMSG_RESET_WEEKLY_CURRENCY`, `SMSG_ARENA_TEAM_STATS`).
    pub packets_to_deliver: Vec<(ObjectGuid, Vec<u8>)>,
}

/// Execute C++ `World::ResetRandomBG` (`World.cpp:3761-3774`):
/// 1. Delete `character_battleground_random` rows strictly outside map locks.
/// 2. On commit, clear `is_random_bg_winner_like_cpp` on every online canonical `Player`.
pub async fn run_daily_random_bg_reset_like_cpp(
    map_manager: &SharedCanonicalMapManager,
    online_guids: &[ObjectGuid],
    reset_port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
) -> DailyRandomBgResetSummaryLikeCpp {
    let mut summary = DailyRandomBgResetSummaryLikeCpp::default();
    match reset_port.reset_random_bg_all_db_like_cpp().await {
        PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed => {
            summary.db_committed = true;
        }
        PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
        | PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
            warn!(error = %reason, "Periodic ResetRandomBG DB delete did not commit");
            return summary;
        }
    }

    if let Ok(mut guard) = map_manager.lock() {
        guard.do_for_all_maps_mut(|managed| {
            let map = managed.map_mut();
            for &guid in online_guids {
                if let Some(player) = map.get_typed_player_mut(guid) {
                    if player.gameplay_state().is_random_bg_winner_like_cpp {
                        summary.online_players_cleared += 1;
                    }
                    player.gameplay_state_mut().is_random_bg_winner_like_cpp = false;
                }
            }
        });
    }
    summary
}

/// Execute C++ 3.4.3 `World::ResetCurrencyWeekCap` + `Player::ResetCurrencyWeekCap` +
/// `ArenaTeam::FinishWeek` (`World.cpp:3735-3745`, `Player.cpp:7123-7143`, `ArenaTeam.cpp:777-795`):
///
/// - 3.4.3 default (`award_legacy_arena_points == false`): zeroes team and member `week_games` /
///   `week_wins` without legacy 3.3.5 Arena Point payout (matching `woltk-trinity-legacy` `ArenaTeam.cpp:777`).
/// - Strictly releases all DB/map/arena locks across `.await` and emits `SMSG_RESET_WEEKLY_CURRENCY`
///   (`0x2575`) and `SMSG_ARENA_TEAM_STATS` (`0x2764`) for `CONNECTION_TYPE_REALM` delivery.
pub async fn run_weekly_currency_and_arena_reset_like_cpp(
    map_manager: &SharedCanonicalMapManager,
    arena_registry: &Arc<Mutex<ArenaTeamRegistryLikeCpp>>,
    online_guids: &[ObjectGuid],
    reset_port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
    award_legacy_arena_points: bool,
) -> WeeklyCurrencyAndArenaResetSummaryLikeCpp {
    let mut summary = WeeklyCurrencyAndArenaResetSummaryLikeCpp::default();

    // 1. DB: UPDATE character_currency SET WeeklyQuantity = 0 (outside all locks).
    match reset_port.reset_currency_week_cap_db_like_cpp().await {
        PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed => {
            summary.currency_db_committed = true;
        }
        PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
        | PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
            warn!(error = %reason, "Periodic ResetCurrencyWeekCap DB update did not commit");
            return summary;
        }
    }

    // 2. Arena teams: finish week in memory under one short registry lock and collect persist rows + notifications.
    let mut persist_rows: Vec<(
        ArenaTeamPersistRowLikeCpp,
        Vec<ArenaTeamMemberPersistRowLikeCpp>,
    )> = Vec::new();
    let mut arena_packets: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
    {
        if let Ok(mut reg) = arena_registry.lock() {
            let active_team_ids: Vec<u32> = reg
                .all_teams_like_cpp()
                .filter(|entry| entry.record.week_games > 0)
                .map(|entry| entry.record.team_id)
                .collect();

            if award_legacy_arena_points {
                let awarded = reg.distribute_weekly_arena_points_and_reset_like_cpp();
                summary.legacy_arena_points_awarded = awarded.len();
                for team_id in active_team_ids {
                    if let Some(entry) = reg.get(team_id) {
                        persist_rows.push(entry.to_persist_rows_like_cpp());
                        let stats_bytes = ArenaTeamStats {
                            team_id: entry.record.team_id,
                            rating: u32::from(entry.record.rating),
                            week_games: u32::from(entry.record.week_games),
                            week_wins: u32::from(entry.record.week_wins),
                            season_games: u32::from(entry.record.season_games),
                            season_wins: u32::from(entry.record.season_wins),
                            rank: entry.record.rank,
                        }
                        .to_bytes();
                        for member in &entry.record.members {
                            if online_guids.contains(&member.guid) {
                                arena_packets.push((member.guid, stats_bytes.clone()));
                            }
                        }
                        summary.arena_teams_reset += 1;
                    }
                }
            } else {
                for team_id in active_team_ids {
                    if let Some(entry) = reg.get_mut(team_id)
                        && entry.record.finish_week_like_cpp()
                    {
                        persist_rows.push(entry.to_persist_rows_like_cpp());
                        let stats_bytes = ArenaTeamStats {
                            team_id: entry.record.team_id,
                            rating: u32::from(entry.record.rating),
                            week_games: u32::from(entry.record.week_games),
                            week_wins: u32::from(entry.record.week_wins),
                            season_games: u32::from(entry.record.season_games),
                            season_wins: u32::from(entry.record.season_wins),
                            rank: entry.record.rank,
                        }
                        .to_bytes();
                        for member in &entry.record.members {
                            if online_guids.contains(&member.guid) {
                                arena_packets.push((member.guid, stats_bytes.clone()));
                            }
                        }
                        summary.arena_teams_reset += 1;
                    }
                }
            }
        }
    }

    // 3. Persist reset Arena teams strictly outside locks.
    match reset_port
        .save_arena_team_weekly_reset_db_like_cpp(persist_rows)
        .await
    {
        PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed => {
            summary.arena_db_committed = true;
        }
        PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
        | PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
            warn!(error = %reason, "Periodic ArenaTeam::FinishWeek DB update did not commit");
        }
    }

    // 4. Zero online players' WeeklyQuantity under a short map lock.
    if let Ok(mut guard) = map_manager.lock() {
        guard.do_for_all_maps_mut(|managed| {
            let map = managed.map_mut();
            for &guid in online_guids {
                if let Some(player) = map.get_typed_player_mut(guid) {
                    summary.currencies_zeroed += player
                        .gameplay_state_mut()
                        .reset_currency_weekly_quantities_like_cpp();
                }
            }
        });
    }

    // 5. Queue SMSG_ARENA_TEAM_STATS & SMSG_RESET_WEEKLY_CURRENCY (`CONNECTION_TYPE_REALM`).
    summary.packets_to_deliver.extend(arena_packets);
    let reset_currency_bytes = ResetWeeklyCurrency.to_bytes();
    for &guid in online_guids {
        summary
            .packets_to_deliver
            .push((guid, reset_currency_bytes.clone()));
        summary.online_players_notified += 1;
    }

    summary
}
