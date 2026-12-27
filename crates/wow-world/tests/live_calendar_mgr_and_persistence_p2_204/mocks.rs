// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mock persistence ports for `live_calendar_mgr_and_persistence_p2_204`.

use std::sync::{Arc, Mutex};

use wow_persistence::{
    AchievementCriteriaPersistenceOutcomeLikeCpp, ArenaPetPersistenceOutcomeLikeCpp,
    ArenaTeamMemberPersistRowLikeCpp, ArenaTeamPersistRowLikeCpp, ArenaTeamPersistencePortLikeCpp,
    CalendarEventPersistRowLikeCpp, CalendarInvitePersistRowLikeCpp,
    CalendarPersistenceOutcomeLikeCpp, CalendarPersistencePortLikeCpp,
    GuildAchievementPersistRowLikeCpp, GuildAchievementPersistencePortLikeCpp,
    GuildBankEventLogPersistRowLikeCpp, GuildCreatePersistRequestLikeCpp,
    GuildCriteriaProgressPersistRowLikeCpp, GuildEventLogPersistRowLikeCpp,
    GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp, GuildRankPersistRowLikeCpp,
    LoadedArenaSnapshotLikeCpp, LoadedCalendarSnapshotLikeCpp, LoadedGuildSnapshotLikeCpp,
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    PersistenceFutureLikeCpp,
};

#[derive(Debug, Default)]
pub(super) struct MockCalendarStoreState {
    pub(super) snapshot: LoadedCalendarSnapshotLikeCpp,
    pub(super) next_outcome: Option<CalendarPersistenceOutcomeLikeCpp>,
    pub(super) upserted_events: Vec<u64>,
    pub(super) upserted_invites: Vec<u64>,
    pub(super) deleted_events: Vec<u64>,
    pub(super) deleted_invites: Vec<u64>,
}

pub(super) struct MockCalendarPersistencePort {
    pub(super) state: Mutex<MockCalendarStoreState>,
}

impl MockCalendarPersistencePort {
    pub(super) fn new(snapshot: LoadedCalendarSnapshotLikeCpp) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(MockCalendarStoreState {
                snapshot,
                ..Default::default()
            }),
        })
    }

    pub(super) fn set_next_outcome(&self, outcome: Option<CalendarPersistenceOutcomeLikeCpp>) {
        self.state.lock().unwrap().next_outcome = outcome;
    }

    fn take_outcome(&self) -> CalendarPersistenceOutcomeLikeCpp {
        self.state
            .lock()
            .unwrap()
            .next_outcome
            .take()
            .unwrap_or(CalendarPersistenceOutcomeLikeCpp::Committed)
    }
}

impl CalendarPersistencePortLikeCpp for MockCalendarPersistencePort {
    fn load_all_calendar_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedCalendarSnapshotLikeCpp, String>> {
        let snap = self.state.lock().unwrap().snapshot.clone();
        Box::pin(async move { Ok(snap) })
    }

    fn upsert_event_and_invites_like_cpp(
        &self,
        event: CalendarEventPersistRowLikeCpp,
        invites: Vec<CalendarInvitePersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        let outcome = self.take_outcome();
        if matches!(outcome, CalendarPersistenceOutcomeLikeCpp::Committed) {
            let mut guard = self.state.lock().unwrap();
            guard.upserted_events.push(event.event_id);
            for inv in invites {
                guard.upserted_invites.push(inv.invite_id);
            }
        }
        Box::pin(async move { outcome })
    }

    fn upsert_invite_like_cpp(
        &self,
        invite: CalendarInvitePersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        let outcome = self.take_outcome();
        if matches!(outcome, CalendarPersistenceOutcomeLikeCpp::Committed) {
            self.state
                .lock()
                .unwrap()
                .upserted_invites
                .push(invite.invite_id);
        }
        Box::pin(async move { outcome })
    }

    fn delete_event_and_invites_like_cpp(
        &self,
        event_id: u64,
        invite_ids: Vec<u64>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        let outcome = self.take_outcome();
        if matches!(outcome, CalendarPersistenceOutcomeLikeCpp::Committed) {
            let mut guard = self.state.lock().unwrap();
            guard.deleted_events.push(event_id);
            guard.deleted_invites.extend(invite_ids);
        }
        Box::pin(async move { outcome })
    }

    fn delete_invite_like_cpp(
        &self,
        invite_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        let outcome = self.take_outcome();
        if matches!(outcome, CalendarPersistenceOutcomeLikeCpp::Committed) {
            self.state.lock().unwrap().deleted_invites.push(invite_id);
        }
        Box::pin(async move { outcome })
    }

    fn delete_events_and_invites_batch_like_cpp(
        &self,
        event_ids: Vec<u64>,
        invite_ids: Vec<u64>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        let outcome = self.take_outcome();
        if matches!(outcome, CalendarPersistenceOutcomeLikeCpp::Committed) {
            let mut guard = self.state.lock().unwrap();
            guard.deleted_events.extend(event_ids);
            guard.deleted_invites.extend(invite_ids);
        }
        Box::pin(async move { outcome })
    }
}

pub(super) struct NoopGuildPort;
impl GuildPersistencePortLikeCpp for NoopGuildPort {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedGuildSnapshotLikeCpp::default()) })
    }
    fn create_guild_like_cpp(
        &self,
        _: GuildCreatePersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn disband_guild_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn remove_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_member_rank_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_leader_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: u64,
        _: u8,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_motd_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_info_text_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_member_note_like_cpp(
        &self,
        _: u64,
        _: String,
        _: bool,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_rank_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_rank_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn shift_rank_orders_like_cpp(
        &self,
        _: u64,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_rank_permissions_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_emblem_like_cpp(
        &self,
        _: u64,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn buy_guild_bank_tab_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_tab_info_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: String,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_tab_text_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_money_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<(u64, u64)>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn upsert_guild_bank_item_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: u8,
        _: Option<u64>,
        _: Option<(u64, [u32; 8])>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
}

pub(super) struct NoopGuildAchPort;
impl GuildAchievementPersistencePortLikeCpp for NoopGuildAchPort {
    fn load_guild_achievements_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildAchievementPersistRowLikeCpp>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn load_guild_criteria_progress_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildCriteriaProgressPersistRowLikeCpp>, String>>
    {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_guild_achievements_and_criteria_like_cpp<'a>(
        &'a self,
        _: u64,
        _: &'a [GuildAchievementPersistRowLikeCpp],
        _: &'a [GuildCriteriaProgressPersistRowLikeCpp],
    ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_all_guild_achievements_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
    }
}

pub(super) struct NoopArenaPort;
impl ArenaTeamPersistencePortLikeCpp for NoopArenaPort {
    fn load_all_arena_teams_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedArenaSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedArenaSnapshotLikeCpp::default()) })
    }
    fn create_arena_team_like_cpp(
        &self,
        _: ArenaTeamPersistRowLikeCpp,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_arena_team_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_arena_member_like_cpp(
        &self,
        _: u32,
        _: u64,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn remove_arena_member_like_cpp(
        &self,
        _: u32,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_arena_captain_like_cpp(
        &self,
        _: u32,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_arena_team_name_like_cpp(
        &self,
        _: u32,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn save_arena_match_stats_like_cpp(
        &self,
        _: ArenaTeamPersistRowLikeCpp,
        _: Vec<ArenaTeamMemberPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
}

pub(super) struct NoopQuestResetPort;
impl PeriodicQuestResetPersistencePortLikeCpp for NoopQuestResetPort {
    fn reset_daily_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_weekly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_monthly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
}
