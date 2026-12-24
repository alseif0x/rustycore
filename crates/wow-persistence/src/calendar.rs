// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free persistence capability for WotLK 3.4.3 `CalendarMgr`
//! (`calendar_events` and `calendar_invites`, Wave P2.204 / `#48`).

use crate::PersistenceFutureLikeCpp;

/// Durable row for `calendar_events`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventPersistRowLikeCpp {
    pub event_id: u64,
    pub owner_guid_low: u64,
    pub title: String,
    pub description: String,
    pub event_type: u8,
    pub texture_id: i32,
    pub date_unix: i64,
    pub flags: u32,
    pub lock_date_unix: i64,
}

/// Durable row for `calendar_invites`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarInvitePersistRowLikeCpp {
    pub invite_id: u64,
    pub event_id: u64,
    pub invitee_guid_low: u64,
    pub sender_guid_low: u64,
    pub status: u8,
    pub response_time_unix: i64,
    pub moderation_rank: u8,
    pub note: String,
}

/// Startup hydration snapshot loaded from `calendar_events` + `calendar_invites`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedCalendarSnapshotLikeCpp {
    pub events: Vec<CalendarEventPersistRowLikeCpp>,
    pub invites: Vec<CalendarInvitePersistRowLikeCpp>,
}

/// Durable commit classification for calendar mutations (COMMIT-fence safe).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarPersistenceOutcomeLikeCpp {
    Committed,
    PreCommitFailure(String),
    UnknownCommit(String),
}

/// SQLx-free port implemented by `wow-database::MariaDbCalendarPersistenceAdapterLikeCpp`.
pub trait CalendarPersistencePortLikeCpp: Send + Sync {
    /// Load all events and invites on startup (`CalendarMgr::LoadFromDB`).
    fn load_all_calendar_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedCalendarSnapshotLikeCpp, String>>;

    /// Atomically upsert a calendar event and zero or more invites (`CHAR_REP_CALENDAR_*`).
    fn upsert_event_and_invites_like_cpp(
        &self,
        event: CalendarEventPersistRowLikeCpp,
        invites: Vec<CalendarInvitePersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp>;

    /// Upsert a single invite (`CHAR_REP_CALENDAR_INVITE`).
    fn upsert_invite_like_cpp(
        &self,
        invite: CalendarInvitePersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp>;

    /// Atomically delete an event and all of its invite IDs (`CHAR_DEL_CALENDAR_*`).
    fn delete_event_and_invites_like_cpp(
        &self,
        event_id: u64,
        invite_ids: Vec<u64>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp>;

    /// Delete one invite (`CHAR_DEL_CALENDAR_INVITE`).
    fn delete_invite_like_cpp(
        &self,
        invite_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp>;

    /// Atomically delete a batch of pruned >30-day events and invites.
    fn delete_events_and_invites_batch_like_cpp(
        &self,
        event_ids: Vec<u64>,
        invite_ids: Vec<u64>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp>;
}
