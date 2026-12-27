// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.47 periodic quest/LFG reset hook builder for the world-server
//! 60-second maintenance loop (`World::CheckScheduledResetTimes`).

use std::sync::{Arc, Mutex};

use crate::world_ops_maintenance as wo;
use rand::Rng as _;
use tracing::warn;
use wow_core::GameTime;
use wow_persistence::{
    ArenaTeamPersistencePortLikeCpp, CalendarPersistenceOutcomeLikeCpp,
    CalendarPersistencePortLikeCpp, ChannelPersistenceOutcomeLikeCpp,
    ChannelPersistencePortLikeCpp, ChannelUsagePersistKeyLikeCpp,
    CorpsePersistenceMutationOutcomeLikeCpp, CustomChannelPersistRowLikeCpp,
    GuildAchievementPersistencePortLikeCpp, GuildPersistencePortLikeCpp,
    MapCorpsePersistencePortLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    SupportBugReportPersistencePortLikeCpp,
};
use wow_world_core::auction_expiry::PeriodicWorldTickHookLikeCpp;
use wow_world_core::session::{
    SharedCanonicalMapManager, global_guild_achievement_registry_like_cpp,
};
use wow_world_core::support_mgr::global_support_mgr_like_cpp;
use wow_world_instances::{
    PeriodicQuestResetScheduleLikeCpp, global_arena_team_registry_like_cpp,
    hydrate_arena_team_registry_from_port_like_cpp, run_periodic_quest_resets_across_maps_like_cpp,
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

/// COMMIT-fenced C++ `QuestPoolMgr::Change{Daily,Weekly,Monthly}Quests`
/// (`QuestPools.cpp:258-267`, `World.cpp:3533, 3569, 3608`, Wave P2.226).
///
/// Plans candidate active quests under a brief read lock, persists via
/// `CHAR_DEL_POOL_QUEST_SAVE` + `CHAR_INS_POOL_QUEST_SAVE` strictly outside all locks,
/// and swaps live in-memory active quests ONLY when the DB transaction returns `Committed`.
pub async fn rotate_quest_pools_for_kind_like_cpp(
    store: &wow_data::quest::QuestPoolStoreLikeCpp,
    kind: wow_data::quest::QuestPoolKindLikeCpp,
    quest_reset_port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
) -> usize {
    let planned = store.plan_regenerate_kind_like_cpp(kind);
    commit_planned_quest_pool_rotation_like_cpp(store, kind, planned, quest_reset_port).await
}

/// Deterministic RNG variant of [`rotate_quest_pools_for_kind_like_cpp`] for tests.
pub async fn rotate_quest_pools_for_kind_with_rng_like_cpp(
    store: &wow_data::quest::QuestPoolStoreLikeCpp,
    kind: wow_data::quest::QuestPoolKindLikeCpp,
    quest_reset_port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
    rng_range: impl FnMut(usize, usize) -> usize,
) -> usize {
    let planned = store.plan_regenerate_kind_with_rng_like_cpp(kind, rng_range);
    commit_planned_quest_pool_rotation_like_cpp(store, kind, planned, quest_reset_port).await
}

async fn commit_planned_quest_pool_rotation_like_cpp(
    store: &wow_data::quest::QuestPoolStoreLikeCpp,
    kind: wow_data::quest::QuestPoolKindLikeCpp,
    planned: Vec<wow_data::quest::QuestPoolRegeneratedSelectionLikeCpp>,
    quest_reset_port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
) -> usize {
    if planned.is_empty() {
        return 0;
    }
    let rows: Vec<(u32, Vec<u32>)> = planned
        .iter()
        .map(|sel| (sel.pool_id, sel.active_quests.clone()))
        .collect();
    match quest_reset_port
        .save_pool_quest_selections_db_like_cpp(rows)
        .await
    {
        wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed => {
            store.apply_regenerated_selections_like_cpp(&planned)
        }
        wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
            reason,
        }
        | wow_persistence::PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
            reason,
        } => {
            warn!(
                ?kind,
                error = %reason,
                "Periodic quest-pool rotation DB transaction did not commit; keeping prior live pool selections"
            );
            0
        }
    }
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

/// C++ `WUPDATE_CORPSES` (`World.cpp:2400`: 20 minutes) decay sweep cadence state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CorpseDecayScheduleLikeCpp {
    pub next_sweep_unix_secs: i64,
}

impl CorpseDecayScheduleLikeCpp {
    pub fn init_for_now_like_cpp(now_unix_secs: i64) -> Self {
        Self {
            next_sweep_unix_secs: now_unix_secs
                .saturating_add(wow_map::CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP),
        }
    }

    pub fn is_due_and_advance_like_cpp(&mut self, now_unix_secs: i64) -> bool {
        if now_unix_secs >= self.next_sweep_unix_secs {
            self.next_sweep_unix_secs =
                now_unix_secs.saturating_add(wow_map::CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP);
            true
        } else {
            false
        }
    }
}

/// Summary of one `Map::RemoveOldCorpses` periodic sweep across all active maps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeriodicCorpseDecaySummaryLikeCpp {
    pub converted_corpses: usize,
    pub created_bones: usize,
    pub removed_bones: usize,
    pub db_deletes_committed: usize,
    pub db_deletes_failed: usize,
    pub dirty_maps: Vec<(u16, u32)>,
}

/// C++ `WUPDATE_CHANNEL_SAVE` (`World.cpp:2420, 2592-2603`) cadence state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelSaveScheduleLikeCpp {
    pub interval_secs: i64,
    pub next_save_unix_secs: i64,
}

impl ChannelSaveScheduleLikeCpp {
    #[must_use]
    pub fn init_for_now_like_cpp(now_unix_secs: i64, save_interval_minutes: u32) -> Self {
        let interval_secs = i64::from(save_interval_minutes.max(1)).saturating_mul(60);
        Self {
            interval_secs,
            next_save_unix_secs: now_unix_secs.saturating_add(interval_secs),
        }
    }

    pub fn is_due_and_advance_like_cpp(&mut self, now_unix_secs: i64) -> bool {
        if now_unix_secs >= self.next_save_unix_secs {
            self.next_save_unix_secs = now_unix_secs.saturating_add(self.interval_secs);
            true
        } else {
            false
        }
    }
}

/// Optional configuration for periodic `ChannelMgr::SaveToDB` (`WUPDATE_CHANNEL_SAVE`)
/// inside the world-server maintenance hook (Wave P2.227).
#[derive(Clone)]
pub struct PeriodicChannelSaveConfigLikeCpp {
    pub channel_registry: Arc<wow_social::channel::ChannelRegistry>,
    pub channel_port: Arc<dyn ChannelPersistencePortLikeCpp>,
    pub save_interval_minutes: u32,
}

/// Summary of one `ChannelMgr::SaveToDB` periodic flush.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelSaveFlushSummaryLikeCpp {
    pub upserted_channels: usize,
    pub usage_updated_channels: usize,
    pub committed: bool,
}

/// Hydrate persisted custom chat channels at startup strictly outside any registry lock
/// (`ChannelMgr::LoadFromDB`, `ChannelMgr.cpp:40-112`, Wave P2.227).
pub async fn hydrate_startup_custom_channels_like_cpp(
    channel_registry: &wow_social::channel::ChannelRegistry,
    channel_port: &dyn ChannelPersistencePortLikeCpp,
    realm_id: u16,
    preserve_custom_channels: bool,
    preserve_duration_days: u32,
    cross_faction_channels: bool,
) -> usize {
    channel_registry.set_preserve_custom_channels_like_cpp(preserve_custom_channels);
    if !preserve_custom_channels {
        return 0;
    }
    if preserve_duration_days > 0 {
        let max_age_secs = preserve_duration_days.saturating_mul(86_400);
        match channel_port.purge_old_channels_like_cpp(max_age_secs).await {
            ChannelPersistenceOutcomeLikeCpp::Committed => {}
            ChannelPersistenceOutcomeLikeCpp::PreCommitFailure(err)
            | ChannelPersistenceOutcomeLikeCpp::UnknownCommit(err) => {
                warn!(error = %err, "Startup CHAR_DEL_OLD_CHANNELS failed");
            }
        }
    }
    let rows = match channel_port.load_custom_channels_like_cpp().await {
        Ok(rows) => rows,
        Err(err) => {
            warn!(error = %err, "Startup custom channel load skipped");
            return 0;
        }
    };
    let inputs: Vec<wow_social::channel::HydratedCustomChannelInputLikeCpp> = rows
        .into_iter()
        .map(
            |row| wow_social::channel::HydratedCustomChannelInputLikeCpp {
                name: row.name,
                team: row.team,
                announce: row.announce,
                ownership: row.ownership,
                password: row.password,
                banned_list: row.banned_list,
            },
        )
        .collect();
    let outcome = channel_registry.hydrate_custom_channel_rows_like_cpp(
        realm_id,
        cross_faction_channels,
        &inputs,
    );
    if !outcome.invalid_rows_to_delete.is_empty() {
        let invalid_keys = outcome
            .invalid_rows_to_delete
            .into_iter()
            .map(|(name, team)| ChannelUsagePersistKeyLikeCpp { name, team })
            .collect();
        match channel_port.delete_channels_like_cpp(invalid_keys).await {
            ChannelPersistenceOutcomeLikeCpp::Committed => {}
            ChannelPersistenceOutcomeLikeCpp::PreCommitFailure(err)
            | ChannelPersistenceOutcomeLikeCpp::UnknownCommit(err) => {
                warn!(error = %err, "Startup CHAR_DEL_CHANNEL cleanup for invalid rows failed");
            }
        }
    }
    outcome.loaded_count
}

/// COMMIT-fenced C++ `ChannelMgr::SaveToDB` (`ChannelMgr.cpp:154-158`, `Channel.cpp:122-155`,
/// Wave P2.227). Reads dirty/due custom channels under brief `DashMap` iteration, executes
/// `CHAR_UPD_CHANNEL` / `CHAR_UPD_CHANNEL_USAGE` strictly outside locks, and clears dirty flags
/// + advances `_nextActivityUpdateTime` ONLY when the transaction returns `Committed`.
pub async fn flush_due_custom_channels_like_cpp(
    channel_registry: &wow_social::channel::ChannelRegistry,
    channel_port: &dyn ChannelPersistencePortLikeCpp,
    now_unix_secs: i64,
    save_interval_minutes: u32,
) -> ChannelSaveFlushSummaryLikeCpp {
    if !channel_registry.preserve_custom_channels_like_cpp() {
        return ChannelSaveFlushSummaryLikeCpp::default();
    }
    let plan = channel_registry.plan_due_db_updates_like_cpp(now_unix_secs);
    if plan.is_empty() {
        return ChannelSaveFlushSummaryLikeCpp::default();
    }
    let upsert_count = plan.upserts.len();
    let usage_count = plan.usage_updates.len();
    let upserts: Vec<CustomChannelPersistRowLikeCpp> = plan
        .upserts
        .into_iter()
        .map(|u| CustomChannelPersistRowLikeCpp {
            name: u.name,
            team: u.team,
            announce: u.announce,
            ownership: u.ownership,
            password: u.password,
            banned_list: u.banned_list,
        })
        .collect();
    let usage_updates: Vec<ChannelUsagePersistKeyLikeCpp> = plan
        .usage_updates
        .into_iter()
        .map(|u| ChannelUsagePersistKeyLikeCpp {
            name: u.name,
            team: u.team,
        })
        .collect();
    match channel_port
        .save_channel_batch_like_cpp(upserts, usage_updates)
        .await
    {
        ChannelPersistenceOutcomeLikeCpp::Committed => {
            // C++ `Channel.cpp:154`: `now + urand(1 * MINUTE, 6 * MINUTE) * max(1u, interval)`.
            let jitter_secs = rand::thread_rng()
                .gen_range(60i64..=360i64)
                .saturating_mul(i64::from(save_interval_minutes.max(1)));
            channel_registry.commit_db_updates_like_cpp(
                &plan.commit_tokens,
                now_unix_secs.saturating_add(jitter_secs),
            );
            ChannelSaveFlushSummaryLikeCpp {
                upserted_channels: upsert_count,
                usage_updated_channels: usage_count,
                committed: true,
            }
        }
        ChannelPersistenceOutcomeLikeCpp::PreCommitFailure(err)
        | ChannelPersistenceOutcomeLikeCpp::UnknownCommit(err) => {
            warn!(
                error = %err,
                upserts = upsert_count,
                usage_updates = usage_count,
                "Periodic ChannelMgr::SaveToDB did not commit; keeping channels dirty for retry"
            );
            ChannelSaveFlushSummaryLikeCpp::default()
        }
    }
}

/// Optional configuration for periodic `Map::RemoveOldCorpses` sweeps inside the
/// world-server maintenance hook (Wave P2.220).
#[derive(Clone)]
pub struct PeriodicCorpseDecayConfigLikeCpp {
    pub corpse_port: Arc<dyn MapCorpsePersistencePortLikeCpp>,
    pub bones_world_enabled: bool,
    pub bones_bg_enabled: bool,
}

/// Runs C++ `Map::RemoveOldCorpses` (`Map.cpp:3804-3828`) across all canonical maps:
/// 1. Under a brief `MapManager` lock, converts `>3d` resurrectable corpses to bones
///    (respecting `Death.Bones.World` / `Death.Bones.BattlegroundOrArena`) and removes
///    `>60m` expired bones.
/// 2. Strictly outside the `MapManager` lock, deletes converted corpse rows via
///    `MapCorpsePersistencePortLikeCpp::delete_corpse_like_cpp` and queues affected
///    `(map_id, instance_id)` keys onto `wow_map::push_pending_corpse_decay_dirty_maps_like_cpp`
///    for visibility refresh on the next map tick.
pub async fn run_periodic_corpse_decay_across_maps_like_cpp(
    map_manager: &SharedCanonicalMapManager,
    corpse_port: Option<&dyn MapCorpsePersistencePortLikeCpp>,
    now_unix_secs: i64,
    bones_world_enabled: bool,
    bones_bg_enabled: bool,
) -> PeriodicCorpseDecaySummaryLikeCpp {
    let mut summary = PeriodicCorpseDecaySummaryLikeCpp::default();
    let mut owner_guids_to_delete = Vec::new();
    {
        let Ok(mut guard) = map_manager.lock() else {
            return summary;
        };
        guard.do_for_all_maps_mut(|managed| {
            let bones_enabled = match managed.kind() {
                wow_map::ManagedMapKind::Battleground => bones_bg_enabled,
                _ => bones_world_enabled,
            };
            let outcome = managed
                .map_mut()
                .remove_old_corpses_like_cpp(now_unix_secs, bones_enabled);
            if outcome.any_changed() {
                summary.converted_corpses += outcome.converted_owner_guids.len();
                summary.created_bones += outcome.converted_bones_guids.len();
                summary.removed_bones += outcome.removed_bones_guids.len();
                owner_guids_to_delete.extend(outcome.converted_owner_guids);
                if let Ok(map_id) = u16::try_from(managed.map_id()) {
                    let key = (map_id, managed.instance_id());
                    if !summary.dirty_maps.contains(&key) {
                        summary.dirty_maps.push(key);
                    }
                }
            }
        });
    }

    if let Some(port) = corpse_port {
        for owner_guid in owner_guids_to_delete {
            match port
                .delete_corpse_like_cpp(owner_guid.counter() as u64)
                .await
            {
                CorpsePersistenceMutationOutcomeLikeCpp::Committed => {
                    summary.db_deletes_committed += 1;
                }
                CorpsePersistenceMutationOutcomeLikeCpp::Failed { reason } => {
                    summary.db_deletes_failed += 1;
                    warn!(
                        owner = %owner_guid,
                        error = %reason,
                        "Periodic RemoveOldCorpses DB corpse delete failed"
                    );
                }
            }
        }
    }

    if !summary.dirty_maps.is_empty() {
        wow_map::push_pending_corpse_decay_dirty_maps_like_cpp(&summary.dirty_maps);
    }

    summary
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
    build_periodic_quest_reset_hook_with_maintenance_like_cpp(
        map_manager,
        quest_reset_port,
        daily_reset_hour_utc,
        weekly_reset_wday,
        guild_registry,
        guild_persistence,
        guild_achievement_port,
        calendar,
        None,
    )
}

/// Full world-server periodic maintenance hook adding `WUPDATE_CORPSES` (`Map::RemoveOldCorpses`,
/// 20-minute cadence, Wave P2.220) alongside quest/LFG/guild/calendar/achievement ticks.
#[allow(clippy::too_many_arguments)]
pub fn build_periodic_quest_reset_hook_with_maintenance_like_cpp(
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
    corpse_decay: Option<PeriodicCorpseDecayConfigLikeCpp>,
) -> PeriodicWorldTickHookLikeCpp {
    build_periodic_quest_reset_hook_with_all_maintenance_like_cpp(
        map_manager,
        quest_reset_port,
        daily_reset_hour_utc,
        weekly_reset_wday,
        guild_registry,
        guild_persistence,
        guild_achievement_port,
        calendar,
        corpse_decay,
        None,
    )
}

/// Full world-server periodic maintenance hook adding `WUPDATE_CHANNEL_SAVE`
/// (`ChannelMgr::SaveToDB`, Wave P2.227) alongside `WUPDATE_CORPSES`, quest/quest-pool,
/// LFG, guild, calendar, and guild-achievement periodic tasks.
#[allow(clippy::too_many_arguments)]
pub fn build_periodic_quest_reset_hook_with_all_maintenance_like_cpp(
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
    corpse_decay: Option<PeriodicCorpseDecayConfigLikeCpp>,
    channel_save: Option<PeriodicChannelSaveConfigLikeCpp>,
) -> PeriodicWorldTickHookLikeCpp {
    let now_init = GameTime::now().as_secs() as i64;
    let schedule = Arc::new(Mutex::new(
        PeriodicQuestResetScheduleLikeCpp::init_for_now_like_cpp(
            now_init,
            daily_reset_hour_utc,
            weekly_reset_wday,
        ),
    ));
    let corpse_schedule = Arc::new(Mutex::new(
        CorpseDecayScheduleLikeCpp::init_for_now_like_cpp(now_init),
    ));
    let channel_save_schedule = Arc::new(Mutex::new(
        ChannelSaveScheduleLikeCpp::init_for_now_like_cpp(
            now_init,
            channel_save
                .as_ref()
                .map_or(5, |cfg| cfg.save_interval_minutes),
        ),
    ));
    let ops_init = wo::WorldOpsMaintenanceScheduleLikeCpp::new_at_like_cpp(now_init.max(0) as u64);
    let ops_sched = Arc::new(Mutex::new(ops_init));
    Box::new(move |now_unix_secs, online_guids| {
        let map_manager = Arc::clone(&map_manager);
        let quest_reset_port = Arc::clone(&quest_reset_port);
        let guild_registry = guild_registry.clone();
        let guild_persistence = guild_persistence.clone();
        let guild_achievement_port = guild_achievement_port.clone();
        let calendar = calendar.clone();
        let corpse_decay = corpse_decay.clone();
        let channel_save = channel_save.clone();
        let schedule = Arc::clone(&schedule);
        let corpse_schedule = Arc::clone(&corpse_schedule);
        let channel_save_schedule = Arc::clone(&channel_save_schedule);
        let ops_sched = Arc::clone(&ops_sched);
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
            if summary.daily_reset_triggered {
                if let Some(pool_store) = wow_data::quest::global_quest_pool_store_like_cpp() {
                    let _ = rotate_quest_pools_for_kind_like_cpp(
                        &pool_store,
                        wow_data::quest::QuestPoolKindLikeCpp::Daily,
                        quest_reset_port.as_ref(),
                    )
                    .await;
                }
                let _ = crate::weekly_currency_and_bg_reset::run_daily_random_bg_reset_like_cpp(
                    &map_manager,
                    &online_guids,
                    quest_reset_port.as_ref(),
                )
                .await;
            }
            if summary.weekly_reset_triggered {
                if let Some(pool_store) = wow_data::quest::global_quest_pool_store_like_cpp() {
                    let _ = rotate_quest_pools_for_kind_like_cpp(
                        &pool_store,
                        wow_data::quest::QuestPoolKindLikeCpp::Weekly,
                        quest_reset_port.as_ref(),
                    )
                    .await;
                }
                // WotLK 3.4.3 default (`ArenaTeam.cpp:777`): zero weekly counters without legacy
                // 3.3.5 Arena Point payouts.
                let award_legacy_arena_points = false;
                let weekly =
                    crate::weekly_currency_and_bg_reset::run_weekly_currency_and_arena_reset_like_cpp(
                        &map_manager,
                        global_arena_team_registry_like_cpp(),
                        &online_guids,
                        quest_reset_port.as_ref(),
                        award_legacy_arena_points,
                    )
                    .await;
                summary.packets_to_deliver.extend(weekly.packets_to_deliver);
            }
            if summary.monthly_reset_triggered
                && let Some(pool_store) = wow_data::quest::global_quest_pool_store_like_cpp()
            {
                let _ = rotate_quest_pools_for_kind_like_cpp(
                    &pool_store,
                    wow_data::quest::QuestPoolKindLikeCpp::Monthly,
                    quest_reset_port.as_ref(),
                )
                .await;
            }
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
                    let reset_bytes = wow_packet::packets::guild::GuildMemberDailyReset.to_bytes();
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
            if let Some(cfg) = corpse_decay.as_ref() {
                let due = corpse_schedule
                    .lock()
                    .ok()
                    .is_some_and(|mut sched| sched.is_due_and_advance_like_cpp(now_unix_secs));
                if due {
                    let _ = run_periodic_corpse_decay_across_maps_like_cpp(
                        &map_manager,
                        Some(cfg.corpse_port.as_ref()),
                        now_unix_secs,
                        cfg.bones_world_enabled,
                        cfg.bones_bg_enabled,
                    )
                    .await;
                }
            }
            if let Some(cfg) = channel_save.as_ref() {
                let due = channel_save_schedule
                    .lock()
                    .ok()
                    .is_some_and(|mut sched| sched.is_due_and_advance_like_cpp(now_unix_secs));
                if due {
                    let _ = flush_due_custom_channels_like_cpp(
                        &cfg.channel_registry,
                        cfg.channel_port.as_ref(),
                        now_unix_secs,
                        cfg.save_interval_minutes,
                    )
                    .await;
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
            let local_ops = ops_sched.lock().ok().map(|g| *g);
            if let Some(mut local_ops) = local_ops {
                let ops = wo::run_world_ops_maintenance_step_like_cpp(
                    wow_world_core::world_ops_runtime::global_world_ops_control_like_cpp(),
                    &mut local_ops,
                    wo::build_world_ops_schedule_config_from_env_like_cpp(),
                    &online_guids,
                    0,
                    now_unix_secs.max(0) as u64,
                )
                .await;
                let _ = ops_sched.lock().map(|mut g| *g = local_ops);
                summary.packets_to_deliver.extend(ops.packets_to_deliver);
            }
            if let Ok(mut guard) = schedule.lock() {
                *guard = local_schedule;
            }
            summary.packets_to_deliver
        })
    })
}
