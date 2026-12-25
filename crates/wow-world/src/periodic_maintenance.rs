// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.47 periodic quest/LFG reset hook builder for the world-server
//! 60-second maintenance loop (`World::CheckScheduledResetTimes`).

use std::sync::{Arc, Mutex};

use tracing::warn;
use wow_core::GameTime;
use wow_persistence::{
    ArenaTeamPersistencePortLikeCpp, CalendarPersistenceOutcomeLikeCpp,
    CalendarPersistencePortLikeCpp, GuildAchievementPersistencePortLikeCpp,
    GuildPersistencePortLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    SupportBugReportPersistencePortLikeCpp,
};
use wow_world_core::auction_expiry::PeriodicWorldTickHookLikeCpp;
use wow_world_core::session::{
    SharedCanonicalMapManager, global_guild_achievement_registry_like_cpp,
};
use wow_world_core::support_mgr::global_support_mgr_like_cpp;
use wow_world_instances::{
    PeriodicQuestResetScheduleLikeCpp, global_arena_team_registry_like_cpp,
    hydrate_arena_team_registry_from_port_like_cpp,
    run_periodic_quest_resets_across_maps_like_cpp,
};

/// Counts loaded by [`hydrate_startup_social_state_like_cpp`] during server startup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartupSocialHydrationSummaryLikeCpp {
    pub guilds_loaded: usize,
    pub guild_achievements_loaded: usize,
    pub petitions_loaded: usize,
    pub petition_signatures_loaded: usize,
    pub arena_teams_loaded: usize,
    pub calendar_events_loaded: usize,
    pub calendar_invites_loaded: usize,
    pub support_bugs_loaded: usize,
    pub support_complaints_loaded: usize,
    pub support_suggestions_loaded: usize,
}

/// Hydrate canonical `SupportMgr` bug/complaint/suggestion tickets at startup
/// strictly outside any registry lock (`SupportMgr::Load*Tickets`, Wave P2.216).
pub async fn hydrate_startup_support_tickets_like_cpp(
    support_port: &dyn SupportBugReportPersistencePortLikeCpp,
    realm_id: u16,
) -> (usize, usize, usize) {
    match support_port.load_all_support_tickets_like_cpp().await {
        Ok(snap) => global_support_mgr_like_cpp().hydrate_from_snapshot_like_cpp(snap, realm_id),
        Err(e) => {
            warn!("Support ticket startup load skipped: {e}");
            (0, 0, 0)
        }
    }
}

/// Hydrate canonical guilds, guild achievements, rated arena teams, and calendar state
/// from their SQLx-free persistence ports at `world-server` startup without holding any
/// registry lock across `.await`.
pub async fn hydrate_startup_social_state_like_cpp(
    guild_registry: &wow_social::guild::GuildRegistry,
    guild_port: &dyn GuildPersistencePortLikeCpp,
    guild_achievement_port: &dyn GuildAchievementPersistencePortLikeCpp,
    arena_port: &dyn ArenaTeamPersistencePortLikeCpp,
    calendar: Option<(
        &wow_social::calendar::CalendarRegistryLikeCpp,
        &dyn CalendarPersistencePortLikeCpp,
    )>,
    realm_id: u16,
) -> StartupSocialHydrationSummaryLikeCpp {
    hydrate_startup_social_state_with_support_like_cpp(
        guild_registry,
        guild_port,
        guild_achievement_port,
        arena_port,
        calendar,
        None,
        realm_id,
    )
    .await
}

/// Same as [`hydrate_startup_social_state_like_cpp`], additionally hydrating live
/// `SupportMgr` bug/complaint/suggestion tickets from `support_port`.
#[allow(clippy::too_many_arguments)]
pub async fn hydrate_startup_social_state_with_support_like_cpp(
    guild_registry: &wow_social::guild::GuildRegistry,
    guild_port: &dyn GuildPersistencePortLikeCpp,
    guild_achievement_port: &dyn GuildAchievementPersistencePortLikeCpp,
    arena_port: &dyn ArenaTeamPersistencePortLikeCpp,
    calendar: Option<(
        &wow_social::calendar::CalendarRegistryLikeCpp,
        &dyn CalendarPersistencePortLikeCpp,
    )>,
    support_port: Option<&dyn SupportBugReportPersistencePortLikeCpp>,
    realm_id: u16,
) -> StartupSocialHydrationSummaryLikeCpp {
    let mut summary = StartupSocialHydrationSummaryLikeCpp::default();
    if let Ok(snap) = guild_port.load_all_guilds_like_cpp().await {
        let guild_ids: Vec<u64> = snap.guilds.iter().map(|g| g.guild_id).collect();
        summary.guilds_loaded = wow_world_social::hydrate_guild_registry_from_snapshot_like_cpp(
            guild_registry,
            snap,
            realm_id,
        );
        summary.guild_achievements_loaded = global_guild_achievement_registry_like_cpp()
            .hydrate_guilds_from_port_like_cpp(&guild_ids, realm_id, guild_achievement_port)
            .await;
    }
    match guild_port.load_all_petitions_like_cpp().await {
        Ok(snap) => {
            let (petitions_loaded, petition_signatures_loaded) =
                wow_world_social::hydrate_guild_petitions_from_snapshot_like_cpp(
                    guild_registry,
                    snap,
                    realm_id,
                );
            summary.petitions_loaded = petitions_loaded;
            summary.petition_signatures_loaded = petition_signatures_loaded;
        }
        Err(e) => warn!("Guild petition startup load skipped: {e}"),
    }
    summary.arena_teams_loaded = hydrate_arena_team_registry_from_port_like_cpp(
        global_arena_team_registry_like_cpp(),
        arena_port,
        realm_id,
    )
    .await
    .unwrap_or_else(|e| {
        warn!("Arena team startup load skipped: {e}");
        0
    });
    if let Some((calendar_registry, calendar_port)) = calendar {
        match calendar_port.load_all_calendar_like_cpp().await {
            Ok(snap) => {
                let (events_loaded, invites_loaded) =
                    wow_world_social::hydrate_calendar_registry_from_snapshot_like_cpp(
                        calendar_registry,
                        guild_registry,
                        snap,
                        realm_id,
                    );
                summary.calendar_events_loaded = events_loaded;
                summary.calendar_invites_loaded = invites_loaded;
            }
            Err(e) => warn!("Calendar startup load skipped: {e}"),
        }
    }
    if let Some(port) = support_port {
        let (bugs, complaints, suggestions) =
            hydrate_startup_support_tickets_like_cpp(port, realm_id).await;
        summary.support_bugs_loaded = bugs;
        summary.support_complaints_loaded = complaints;
        summary.support_suggestions_loaded = suggestions;
    }
    summary
}

/// Build the periodic daily/weekly/monthly quest, LFG, guild-bank daily reset,
/// and stale-calendar maintenance hook plugged into
/// `wow_world_core::auction_expiry::spawn_mail_and_auction_expiry_loop_like_cpp`.
pub fn build_periodic_quest_reset_hook_like_cpp(
    map_manager: SharedCanonicalMapManager,
    quest_reset_port: Arc<dyn PeriodicQuestResetPersistencePortLikeCpp>,
    daily_reset_hour_utc: u8,
    weekly_reset_wday: u8,
    guild_registry: Option<Arc<wow_social::guild::GuildRegistry>>,
    guild_achievement_port: Option<Arc<dyn GuildAchievementPersistencePortLikeCpp>>,
    calendar: Option<(
        Arc<wow_social::calendar::CalendarRegistryLikeCpp>,
        Arc<dyn CalendarPersistencePortLikeCpp>,
    )>,
) -> PeriodicWorldTickHookLikeCpp {
    build_periodic_quest_reset_hook_with_guild_persistence_like_cpp(
        map_manager,
        quest_reset_port,
        daily_reset_hour_utc,
        weekly_reset_wday,
        guild_registry,
        None,
        guild_achievement_port,
        calendar,
    )
}

/// Same as [`build_periodic_quest_reset_hook_like_cpp`], additionally persisting
/// guild daily withdrawal resets via `GuildPersistencePortLikeCpp` and emitting
/// `SMSG_GUILD_MEMBER_DAILY_RESET` (`0x29E5`, `Guild.cpp:3591-3602`) to online
/// guild members.
#[allow(clippy::too_many_arguments)]
pub fn build_periodic_quest_reset_hook_with_guild_persistence_like_cpp(
    map_manager: SharedCanonicalMapManager,
    quest_reset_port: Arc<dyn PeriodicQuestResetPersistencePortLikeCpp>,
    daily_reset_hour_utc: u8,
    weekly_reset_wday: u8,
    guild_registry: Option<Arc<wow_social::guild::GuildRegistry>>,
    guild_persistence: Option<Arc<dyn GuildPersistencePortLikeCpp>>,
    guild_achievement_port: Option<Arc<dyn GuildAchievementPersistencePortLikeCpp>>,
    calendar: Option<(
        Arc<wow_social::calendar::CalendarRegistryLikeCpp>,
        Arc<dyn CalendarPersistencePortLikeCpp>,
    )>,
) -> PeriodicWorldTickHookLikeCpp {
    let schedule = Arc::new(Mutex::new(
        PeriodicQuestResetScheduleLikeCpp::init_for_now_like_cpp(
            GameTime::now().as_secs() as i64,
            daily_reset_hour_utc,
            weekly_reset_wday,
        ),
    ));
    Box::new(move |now_unix_secs, online_guids| {
        let map_manager = Arc::clone(&map_manager);
        let quest_reset_port = Arc::clone(&quest_reset_port);
        let guild_registry = guild_registry.clone();
        let guild_persistence = guild_persistence.clone();
        let guild_achievement_port = guild_achievement_port.clone();
        let calendar = calendar.clone();
        let schedule = Arc::clone(&schedule);
        Box::pin(async move {
            let mut local_schedule = match schedule.lock() {
                Ok(guard) => *guard,
                Err(_) => return Vec::new(),
            };
            let mut summary = run_periodic_quest_resets_across_maps_like_cpp(
                &map_manager,
                &online_guids,
                quest_reset_port.as_ref(),
                &mut local_schedule,
                now_unix_secs,
            )
            .await;
            if summary.daily_reset_triggered
                && let Some(reg) = guild_registry.as_ref()
            {
                let persisted = if let Some(port) = guild_persistence.as_ref() {
                    match port.reset_guild_member_withdrawals_like_cpp().await {
                        wow_persistence::GuildPersistenceOutcomeLikeCpp::Committed => true,
                        wow_persistence::GuildPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                            reason,
                        }
                        | wow_persistence::GuildPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                            reason,
                        } => {
                            warn!(error = %reason, "Periodic guild daily withdrawal DB reset did not commit");
                            false
                        }
                    }
                } else {
                    true
                };
                if persisted {
                    reg.reset_all_daily_withdrawals_like_cpp();
                    use wow_packet::ServerPacket;
                    let reset_bytes =
                        wow_packet::packets::guild::GuildMemberDailyReset.to_bytes();
                    for &guid in &online_guids {
                        if reg.guild_id_for_player(&guid).is_some() {
                            summary.packets_to_deliver.push((guid, reset_bytes.clone()));
                        }
                    }
                }
            }
            if let Some((cal_reg, cal_port)) = calendar.as_ref() {
                let pruned = cal_reg.delete_old_events_like_cpp(now_unix_secs);
                if !pruned.deleted_event_ids.is_empty() || !pruned.deleted_invite_ids.is_empty() {
                    match cal_port
                        .delete_events_and_invites_batch_like_cpp(
                            pruned.deleted_event_ids,
                            pruned.deleted_invite_ids,
                        )
                        .await
                    {
                        CalendarPersistenceOutcomeLikeCpp::Committed => {}
                        CalendarPersistenceOutcomeLikeCpp::PreCommitFailure(err)
                        | CalendarPersistenceOutcomeLikeCpp::UnknownCommit(err) => {
                            warn!(error = %err, "Periodic calendar >30d prune DB delete reported non-committed outcome");
                        }
                    }
                }
            }
            if let Some(port) = guild_achievement_port.as_ref() {
                let flush = global_guild_achievement_registry_like_cpp()
                    .flush_dirty_guilds_to_port_like_cpp(port.as_ref())
                    .await;
                if flush.guilds_failed > 0 {
                    warn!(
                        flushed = flush.guilds_flushed,
                        failed = flush.guilds_failed,
                        "Periodic guild achievement flush reported failed guilds; rows kept dirty for retry"
                    );
                }
            }
            if let Ok(mut guard) = schedule.lock() {
                *guard = local_schedule;
            }
            summary.packets_to_deliver
        })
    })
}
