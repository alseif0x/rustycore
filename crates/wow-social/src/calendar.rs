// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical WotLK 3.4.3 `CalendarMgr` authority (`CalendarMgr.h/.cpp`,
//! `CalendarHandler.cpp`, Wave P2.204 / `#48`).
//!
//! Single canonical `RwLock` owning live calendar events, invites, recycled IDs,
//! per-player creation cooldowns, and C++ capacity/permission invariants. All DB
//! persistence and packet fanout happen strictly outside this lock.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::RwLock;

use wow_core::ObjectGuid;

// ── C++ `CalendarMgr.h` limits & defaults ────────────────────────────────────

/// C++ `CALENDAR_MAX_EVENTS` (`CalendarMgr.h:132`).
pub const CALENDAR_MAX_EVENTS_LIKE_CPP: usize = 30;
/// C++ `CALENDAR_MAX_GUILD_EVENTS` (`CalendarMgr.h:133`).
pub const CALENDAR_MAX_GUILD_EVENTS_LIKE_CPP: usize = 100;
/// C++ `CALENDAR_MAX_INVITES` (`CalendarMgr.h:134`).
pub const CALENDAR_MAX_INVITES_LIKE_CPP: usize = 100;
/// C++ `CALENDAR_CREATE_EVENT_COOLDOWN` (`CalendarMgr.h:135`, 5 seconds).
pub const CALENDAR_CREATE_EVENT_COOLDOWN_SECS_LIKE_CPP: i64 = 5;
/// C++ `CALENDAR_OLD_EVENTS_DELETION_TIME` (`CalendarMgr.h:136`, 30 days).
pub const CALENDAR_OLD_EVENTS_DELETION_SECS_LIKE_CPP: i64 = 30 * 24 * 60 * 60;
/// C++ `CALENDAR_DEFAULT_RESPONSE_TIME` (`CalendarMgr.h:137`, 2000-01-01 00:00:00 UTC).
pub const CALENDAR_DEFAULT_RESPONSE_TIME_LIKE_CPP: i64 = 946_684_800;

// ── C++ `CalendarFlags` (`CalendarMgr.h:47-55`) ──────────────────────────────

pub const CALENDAR_FLAG_ALL_ALLOWED_LIKE_CPP: u32 = 0x001;
pub const CALENDAR_FLAG_INVITES_LOCKED_LIKE_CPP: u32 = 0x010;
pub const CALENDAR_FLAG_WITHOUT_INVITES_LIKE_CPP: u32 = 0x040;
pub const CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP: u32 = 0x400;

// ── C++ `CalendarInviteStatus` (`CalendarMgr.h:57-69`) ───────────────────────

pub const CALENDAR_STATUS_INVITED_LIKE_CPP: u8 = 0;
pub const CALENDAR_STATUS_ACCEPTED_LIKE_CPP: u8 = 1;
pub const CALENDAR_STATUS_DECLINED_LIKE_CPP: u8 = 2;
pub const CALENDAR_STATUS_CONFIRMED_LIKE_CPP: u8 = 3;
pub const CALENDAR_STATUS_OUT_LIKE_CPP: u8 = 4;
pub const CALENDAR_STATUS_STANDBY_LIKE_CPP: u8 = 5;
pub const CALENDAR_STATUS_SIGNED_UP_LIKE_CPP: u8 = 6;
pub const CALENDAR_STATUS_NOT_SIGNED_UP_LIKE_CPP: u8 = 7;
pub const CALENDAR_STATUS_TENTATIVE_LIKE_CPP: u8 = 8;
pub const CALENDAR_STATUS_REMOVED_LIKE_CPP: u8 = 9;

// ── C++ `CalendarModerationRank` (`CalendarMgr.h:71-76`) ─────────────────────

pub const CALENDAR_RANK_PLAYER_LIKE_CPP: u8 = 0;
pub const CALENDAR_RANK_MODERATOR_LIKE_CPP: u8 = 1;
pub const CALENDAR_RANK_OWNER_LIKE_CPP: u8 = 2;

// ── C++ `CalendarSendEventType` (`CalendarMgr.h:78-83`) ──────────────────────

pub const CALENDAR_SENDTYPE_GET_LIKE_CPP: u8 = 0;
pub const CALENDAR_SENDTYPE_ADD_LIKE_CPP: u8 = 1;
pub const CALENDAR_SENDTYPE_COPY_LIKE_CPP: u8 = 2;

// ── C++ `CalendarError` (`CalendarMgr.h:97-130`) ─────────────────────────────

pub const CALENDAR_ERROR_OK_LIKE_CPP: u8 = 0;
pub const CALENDAR_ERROR_GUILD_EVENTS_EXCEEDED_LIKE_CPP: u8 = 1;
pub const CALENDAR_ERROR_EVENTS_EXCEEDED_LIKE_CPP: u8 = 2;
pub const CALENDAR_ERROR_SELF_INVITES_EXCEEDED_LIKE_CPP: u8 = 3;
pub const CALENDAR_ERROR_OTHER_INVITES_EXCEEDED_LIKE_CPP: u8 = 4;
pub const CALENDAR_ERROR_PERMISSIONS_LIKE_CPP: u8 = 5;
pub const CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP: u8 = 6;
pub const CALENDAR_ERROR_NOT_INVITED_LIKE_CPP: u8 = 7;
pub const CALENDAR_ERROR_INTERNAL_LIKE_CPP: u8 = 8;
pub const CALENDAR_ERROR_GUILD_PLAYER_NOT_IN_GUILD_LIKE_CPP: u8 = 9;
pub const CALENDAR_ERROR_ALREADY_INVITED_TO_EVENT_S_LIKE_CPP: u8 = 10;
pub const CALENDAR_ERROR_PLAYER_NOT_FOUND_LIKE_CPP: u8 = 11;
pub const CALENDAR_ERROR_NOT_ALLIED_LIKE_CPP: u8 = 12;
pub const CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP: u8 = 13;
pub const CALENDAR_ERROR_INVITES_EXCEEDED_LIKE_CPP: u8 = 14;
pub const CALENDAR_ERROR_INVALID_DATE_LIKE_CPP: u8 = 16;
pub const CALENDAR_ERROR_INVALID_TIME_LIKE_CPP: u8 = 17;
pub const CALENDAR_ERROR_NEEDS_TITLE_LIKE_CPP: u8 = 19;
pub const CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP: u8 = 20;
pub const CALENDAR_ERROR_EVENT_LOCKED_LIKE_CPP: u8 = 21;
pub const CALENDAR_ERROR_DELETE_CREATOR_FAILED_LIKE_CPP: u8 = 22;
pub const CALENDAR_ERROR_NO_INVITE_LIKE_CPP: u8 = 29;
pub const CALENDAR_ERROR_NO_GUILD_INVITES_LIKE_CPP: u8 = 34;

/// Unpack a WotLK 3.4.3 packed `WowTime` (`u32`) sent by the client in session-local time
/// into a UTC Unix timestamp (`CalendarHandler.cpp:118`, `WowTime::SetPackedTime`).
#[must_use]
pub fn unpack_wow_time_to_utc_unix_like_cpp(packed: u32, tz_offset_minutes: i32) -> i64 {
    if packed == 0 {
        return 0;
    }
    let minute = i64::from(packed & 0x3F);
    let hour = i64::from((packed >> 6) & 0x1F);
    let day = i64::from(((packed >> 14) & 0x3F) + 1);
    let month = i64::from(((packed >> 20) & 0x0F) + 1);
    let year = i64::from(((packed >> 24) & 0x1F) + 2000);
    // Howard Hinnant civil-from-days inverse (`days_from_civil`) for exact UTC calendar math.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_epoch = era * 146_097 + doe - 719_468;
    let local_secs = days_since_epoch * 86_400 + hour * 3_600 + minute * 60;
    local_secs - i64::from(tz_offset_minutes) * 60
}

/// Canonical `CalendarEvent` record (`CalendarMgr.h:168-226`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventRecordLikeCpp {
    pub event_id: u64,
    pub owner_guid: ObjectGuid,
    pub guild_id: u64,
    pub event_type: u8,
    pub texture_id: i32,
    pub date_unix: i64,
    pub flags: u32,
    pub title: String,
    pub description: String,
    pub lock_date_unix: i64,
}

impl CalendarEventRecordLikeCpp {
    #[must_use]
    pub const fn is_guild_event(&self) -> bool {
        (self.flags & CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP) != 0
    }

    #[must_use]
    pub const fn is_guild_announcement(&self) -> bool {
        (self.flags & CALENDAR_FLAG_WITHOUT_INVITES_LIKE_CPP) != 0
    }

    #[must_use]
    pub const fn is_locked(&self) -> bool {
        (self.flags & CALENDAR_FLAG_INVITES_LOCKED_LIKE_CPP) != 0
    }
}

/// Canonical `CalendarInvite` record (`CalendarMgr.h:143-166`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarInviteRecordLikeCpp {
    pub invite_id: u64,
    pub event_id: u64,
    pub invitee_guid: ObjectGuid,
    pub sender_guid: ObjectGuid,
    pub response_time_unix: i64,
    pub status: u8,
    pub rank: u8,
    pub note: String,
}

/// Seed invite passed when creating a new event via `CMSG_CALENDAR_ADD_EVENT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarNewInviteSeedLikeCpp {
    pub invitee_guid: ObjectGuid,
    pub status: u8,
    pub rank: u8,
}

/// Result of removing an event or pruning >30-day stale events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CalendarPrunedSummaryLikeCpp {
    pub deleted_event_ids: Vec<u64>,
    pub deleted_invite_ids: Vec<u64>,
}

/// Structured calendar domain error mapped directly to `SMSG_CALENDAR_COMMAND_RESULT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarCommandErrorLikeCpp {
    pub code: u8,
    pub param: String,
}

impl CalendarCommandErrorLikeCpp {
    #[must_use]
    pub fn new(code: u8) -> Self {
        Self {
            code,
            param: String::new(),
        }
    }

    #[must_use]
    pub fn with_param(code: u8, param: impl Into<String>) -> Self {
        Self {
            code,
            param: param.into(),
        }
    }
}

#[derive(Debug, Default)]
struct CalendarInnerLikeCpp {
    events: BTreeMap<u64, CalendarEventRecordLikeCpp>,
    invites_by_event: HashMap<u64, Vec<CalendarInviteRecordLikeCpp>>,
    invite_to_event: HashMap<u64, u64>,
    free_event_ids: VecDeque<u64>,
    free_invite_ids: VecDeque<u64>,
    max_event_id: u64,
    max_invite_id: u64,
    creation_cooldowns: HashMap<ObjectGuid, i64>,
}

impl CalendarInnerLikeCpp {
    fn alloc_event_id(&mut self) -> u64 {
        if let Some(id) = self.free_event_ids.pop_front() {
            return id;
        }
        self.max_event_id = self.max_event_id.saturating_add(1);
        self.max_event_id
    }

    fn alloc_invite_id(&mut self) -> u64 {
        if let Some(id) = self.free_invite_ids.pop_front() {
            return id;
        }
        self.max_invite_id = self.max_invite_id.saturating_add(1);
        self.max_invite_id
    }

    fn free_event_id(&mut self, id: u64) {
        if id == 0 {
            return;
        }
        if id == self.max_event_id {
            self.max_event_id = self.max_event_id.saturating_sub(1);
        } else {
            self.free_event_ids.push_back(id);
        }
    }

    fn free_invite_id(&mut self, id: u64) {
        if id == 0 {
            return;
        }
        if id == self.max_invite_id {
            self.max_invite_id = self.max_invite_id.saturating_sub(1);
        } else {
            self.free_invite_ids.push_back(id);
        }
    }

    fn count_events_created_by(&self, owner: ObjectGuid) -> usize {
        self.events
            .values()
            .filter(|e| e.owner_guid == owner && !e.is_guild_event() && !e.is_guild_announcement())
            .count()
    }

    fn count_guild_events(&self, guild_id: u64) -> usize {
        self.events
            .values()
            .filter(|e| e.guild_id == guild_id && (e.is_guild_event() || e.is_guild_announcement()))
            .count()
    }
}

/// Canonical server-wide `CalendarMgr` registry (`sCalendarMgr`).
#[derive(Debug, Default)]
pub struct CalendarRegistryLikeCpp {
    inner: RwLock<CalendarInnerLikeCpp>,
}

impl CalendarRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Hydrate from startup `calendar_events` and `calendar_invites` rows (`CalendarMgr::LoadFromDB`),
    /// rebuilding `_maxEventId`, `_maxInviteId`, and recycled gap IDs.
    pub fn hydrate_from_records_like_cpp(
        &self,
        events: Vec<CalendarEventRecordLikeCpp>,
        invites: Vec<CalendarInviteRecordLikeCpp>,
    ) -> (usize, usize) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.events.clear();
        guard.invites_by_event.clear();
        guard.invite_to_event.clear();
        guard.free_event_ids.clear();
        guard.free_invite_ids.clear();
        guard.max_event_id = 0;
        guard.max_invite_id = 0;

        let ev_count = events.len();
        for ev in events {
            guard.max_event_id = guard.max_event_id.max(ev.event_id);
            guard.events.insert(ev.event_id, ev);
        }
        let inv_count = invites.len();
        for inv in invites {
            guard.max_invite_id = guard.max_invite_id.max(inv.invite_id);
            guard.invite_to_event.insert(inv.invite_id, inv.event_id);
            guard
                .invites_by_event
                .entry(inv.event_id)
                .or_default()
                .push(inv);
        }

        // Populate free ID deques matching `CalendarMgr.cpp:134-140` (bounded to avoid huge loops on sparse IDs).
        if guard.max_event_id <= 100_000 {
            for id in 1..guard.max_event_id {
                if !guard.events.contains_key(&id) {
                    guard.free_event_ids.push_back(id);
                }
            }
        }
        if guard.max_invite_id <= 200_000 {
            for id in 1..guard.max_invite_id {
                if !guard.invite_to_event.contains_key(&id) {
                    guard.free_invite_ids.push_back(id);
                }
            }
        }
        (ev_count, inv_count)
    }

    #[must_use]
    pub fn get_event(&self, event_id: u64) -> Option<CalendarEventRecordLikeCpp> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.events.get(&event_id).cloned()
    }

    #[must_use]
    pub fn get_invite(&self, invite_id: u64) -> Option<CalendarInviteRecordLikeCpp> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let event_id = *guard.invite_to_event.get(&invite_id)?;
        guard
            .invites_by_event
            .get(&event_id)?
            .iter()
            .find(|i| i.invite_id == invite_id)
            .cloned()
    }

    #[must_use]
    pub fn get_event_invites(&self, event_id: u64) -> Vec<CalendarInviteRecordLikeCpp> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard
            .invites_by_event
            .get(&event_id)
            .cloned()
            .unwrap_or_default()
    }

    /// C++ `CalendarMgr::GetPlayerInvites(guid)`.
    #[must_use]
    pub fn get_player_invites(&self, player_guid: ObjectGuid) -> Vec<CalendarInviteRecordLikeCpp> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        for list in guard.invites_by_event.values() {
            for inv in list {
                if inv.invitee_guid == player_guid {
                    out.push(inv.clone());
                }
            }
        }
        out
    }

    /// C++ `CalendarMgr::GetPlayerEvents(guid)` (events where player is invited OR guild events
    /// belonging to `player_guild_id`).
    #[must_use]
    pub fn get_player_events(
        &self,
        player_guid: ObjectGuid,
        player_guild_id: u64,
    ) -> Vec<CalendarEventRecordLikeCpp> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut event_ids: HashSet<u64> = HashSet::new();
        for (&event_id, list) in &guard.invites_by_event {
            if list.iter().any(|i| i.invitee_guid == player_guid) {
                event_ids.insert(event_id);
            }
        }
        for (&event_id, ev) in &guard.events {
            if ev.owner_guid == player_guid
                || (player_guild_id != 0
                    && ev.guild_id == player_guild_id
                    && (ev.is_guild_event() || ev.is_guild_announcement()))
            {
                event_ids.insert(event_id);
            }
        }
        let mut out: Vec<_> = event_ids
            .into_iter()
            .filter_map(|id| guard.events.get(&id).cloned())
            .collect();
        out.sort_by_key(|e| e.event_id);
        out
    }

    /// C++ `CalendarMgr::GetPlayerNumPending(guid)` (`CalendarMgr.cpp:448-468`).
    #[must_use]
    pub fn get_player_num_pending(&self, player_guid: ObjectGuid) -> u32 {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut count = 0u32;
        for list in guard.invites_by_event.values() {
            for inv in list {
                if inv.invitee_guid == player_guid
                    && matches!(
                        inv.status,
                        CALENDAR_STATUS_INVITED_LIKE_CPP
                            | CALENDAR_STATUS_TENTATIVE_LIKE_CPP
                            | CALENDAR_STATUS_NOT_SIGNED_UP_LIKE_CPP
                    )
                {
                    count = count.saturating_add(1);
                }
            }
        }
        count
    }

    /// Allocate a fresh invite ID for pre-creation invites (`CalendarHandler.cpp:363`).
    #[must_use]
    pub fn next_free_invite_id_like_cpp(&self) -> u64 {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.alloc_invite_id()
    }

    /// Create a calendar event with optional initial invites (`CalendarHandler.cpp:114-194`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_event_like_cpp(
        &self,
        owner_guid: ObjectGuid,
        owner_guild_id: u64,
        event_type: u8,
        texture_id: i32,
        date_unix: i64,
        flags: u32,
        title: String,
        description: String,
        invite_seeds: Vec<CalendarNewInviteSeedLikeCpp>,
        now_unix: i64,
    ) -> Result<
        (CalendarEventRecordLikeCpp, Vec<CalendarInviteRecordLikeCpp>),
        CalendarCommandErrorLikeCpp,
    > {
        if date_unix < now_unix {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP,
            ));
        }
        let guild_scoped = (flags
            & (CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP | CALENDAR_FLAG_WITHOUT_INVITES_LIKE_CPP))
            != 0;
        if guild_scoped && owner_guild_id == 0 {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_GUILD_PLAYER_NOT_IN_GUILD_LIKE_CPP,
            ));
        }
        if invite_seeds.len() > CALENDAR_MAX_INVITES_LIKE_CPP {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_INVITES_EXCEEDED_LIKE_CPP,
            ));
        }

        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if guild_scoped {
            if guard.count_guild_events(owner_guild_id) >= CALENDAR_MAX_GUILD_EVENTS_LIKE_CPP {
                return Err(CalendarCommandErrorLikeCpp::new(
                    CALENDAR_ERROR_GUILD_EVENTS_EXCEEDED_LIKE_CPP,
                ));
            }
        } else if guard.count_events_created_by(owner_guid) >= CALENDAR_MAX_EVENTS_LIKE_CPP {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENTS_EXCEEDED_LIKE_CPP,
            ));
        }
        if guard
            .creation_cooldowns
            .get(&owner_guid)
            .is_some_and(|&until| until > now_unix)
        {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_INTERNAL_LIKE_CPP,
            ));
        }
        guard.creation_cooldowns.insert(
            owner_guid,
            now_unix.saturating_add(CALENDAR_CREATE_EVENT_COOLDOWN_SECS_LIKE_CPP),
        );

        let event_id = guard.alloc_event_id();
        let event = CalendarEventRecordLikeCpp {
            event_id,
            owner_guid,
            guild_id: if guild_scoped { owner_guild_id } else { 0 },
            event_type,
            texture_id,
            date_unix,
            flags,
            title,
            description,
            lock_date_unix: 0,
        };

        let mut created_invites = Vec::new();
        if !event.is_guild_announcement() {
            for seed in invite_seeds {
                let invite_id = guard.alloc_invite_id();
                let invite = CalendarInviteRecordLikeCpp {
                    invite_id,
                    event_id,
                    invitee_guid: seed.invitee_guid,
                    sender_guid: owner_guid,
                    response_time_unix: CALENDAR_DEFAULT_RESPONSE_TIME_LIKE_CPP,
                    status: seed.status,
                    rank: seed.rank,
                    note: String::new(),
                };
                guard.invite_to_event.insert(invite_id, event_id);
                created_invites.push(invite);
            }
            if !created_invites.is_empty() {
                guard
                    .invites_by_event
                    .insert(event_id, created_invites.clone());
            }
        }
        guard.events.insert(event_id, event.clone());
        Ok((event, created_invites))
    }

    /// Update an existing calendar event (`CalendarHandler.cpp:196-220`), returning
    /// `(original_date_unix, updated_event)`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_event_like_cpp(
        &self,
        event_id: u64,
        event_type: u8,
        texture_id: i32,
        date_unix: i64,
        flags: u32,
        title: String,
        description: String,
        now_unix: i64,
    ) -> Result<(i64, CalendarEventRecordLikeCpp), CalendarCommandErrorLikeCpp> {
        if date_unix < now_unix {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP,
            ));
        }
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(ev) = guard.events.get_mut(&event_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
            ));
        };
        let old_date = ev.date_unix;
        ev.event_type = event_type;
        ev.texture_id = texture_id;
        ev.date_unix = date_unix;
        ev.flags = flags;
        ev.title = title;
        ev.description = description;
        Ok((old_date, ev.clone()))
    }

    /// Copy an existing calendar event + all of its invites (`CalendarHandler.cpp:228-304`).
    pub fn copy_event_like_cpp(
        &self,
        source_event_id: u64,
        actor_guid: ObjectGuid,
        actor_guild_id: u64,
        new_date_unix: i64,
        now_unix: i64,
    ) -> Result<
        (CalendarEventRecordLikeCpp, Vec<CalendarInviteRecordLikeCpp>),
        CalendarCommandErrorLikeCpp,
    > {
        if new_date_unix < now_unix {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP,
            ));
        }
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(old_ev) = guard.events.get(&source_event_id).cloned() else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
            ));
        };
        let guild_scoped = old_ev.is_guild_event() || old_ev.is_guild_announcement();
        if guild_scoped {
            if old_ev.guild_id != actor_guild_id {
                return Err(CalendarCommandErrorLikeCpp::new(
                    CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
                ));
            }
            if guard.count_guild_events(actor_guild_id) >= CALENDAR_MAX_GUILD_EVENTS_LIKE_CPP {
                return Err(CalendarCommandErrorLikeCpp::new(
                    CALENDAR_ERROR_GUILD_EVENTS_EXCEEDED_LIKE_CPP,
                ));
            }
        } else {
            if old_ev.owner_guid != actor_guid {
                return Err(CalendarCommandErrorLikeCpp::new(
                    CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
                ));
            }
            if guard.count_events_created_by(actor_guid) >= CALENDAR_MAX_EVENTS_LIKE_CPP {
                return Err(CalendarCommandErrorLikeCpp::new(
                    CALENDAR_ERROR_EVENTS_EXCEEDED_LIKE_CPP,
                ));
            }
        }
        if guard
            .creation_cooldowns
            .get(&actor_guid)
            .is_some_and(|&until| until > now_unix)
        {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_INTERNAL_LIKE_CPP,
            ));
        }
        guard.creation_cooldowns.insert(
            actor_guid,
            now_unix.saturating_add(CALENDAR_CREATE_EVENT_COOLDOWN_SECS_LIKE_CPP),
        );

        let new_event_id = guard.alloc_event_id();
        let mut new_ev = old_ev;
        new_ev.event_id = new_event_id;
        new_ev.date_unix = new_date_unix;

        let old_invites = guard
            .invites_by_event
            .get(&source_event_id)
            .cloned()
            .unwrap_or_default();
        let mut copied_invites = Vec::with_capacity(old_invites.len());
        for old_inv in old_invites {
            let new_inv_id = guard.alloc_invite_id();
            let mut inv = old_inv;
            inv.invite_id = new_inv_id;
            inv.event_id = new_event_id;
            guard.invite_to_event.insert(new_inv_id, new_event_id);
            copied_invites.push(inv);
        }
        if !copied_invites.is_empty() {
            guard
                .invites_by_event
                .insert(new_event_id, copied_invites.clone());
        }
        guard.events.insert(new_event_id, new_ev.clone());
        Ok((new_ev, copied_invites))
    }

    /// Remove an event and all its invites (`CalendarMgr::RemoveEvent`, `CalendarMgr.cpp:165-219`).
    pub fn remove_event_like_cpp(
        &self,
        event_id: u64,
    ) -> Result<
        (CalendarEventRecordLikeCpp, Vec<CalendarInviteRecordLikeCpp>),
        CalendarCommandErrorLikeCpp,
    > {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(ev) = guard.events.remove(&event_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
            ));
        };
        let removed_invites = guard.invites_by_event.remove(&event_id).unwrap_or_default();
        for inv in &removed_invites {
            guard.invite_to_event.remove(&inv.invite_id);
            guard.free_invite_id(inv.invite_id);
        }
        guard.free_event_id(event_id);
        Ok((ev, removed_invites))
    }

    /// Add one invite or guild sign-up to an existing event (`CalendarHandler.cpp:338-414`).
    #[allow(clippy::too_many_arguments)]
    pub fn add_invite_like_cpp(
        &self,
        event_id: u64,
        invitee_guid: ObjectGuid,
        invitee_guild_id: u64,
        sender_guid: ObjectGuid,
        status: u8,
        rank: u8,
        response_time_unix: i64,
        is_signup: bool,
    ) -> Result<
        (CalendarEventRecordLikeCpp, CalendarInviteRecordLikeCpp),
        CalendarCommandErrorLikeCpp,
    > {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(ev) = guard.events.get(&event_id).cloned() else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
            ));
        };
        if is_signup {
            if ev.is_guild_event() && ev.guild_id != invitee_guild_id {
                return Err(CalendarCommandErrorLikeCpp::new(
                    CALENDAR_ERROR_GUILD_PLAYER_NOT_IN_GUILD_LIKE_CPP,
                ));
            }
        } else if ev.is_guild_event() && ev.guild_id == invitee_guild_id && invitee_guild_id != 0 {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_GUILD_INVITES_LIKE_CPP,
            ));
        }
        let existing_len = guard.invites_by_event.get(&event_id).map_or(0, Vec::len);
        if existing_len >= CALENDAR_MAX_INVITES_LIKE_CPP {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_INVITES_EXCEEDED_LIKE_CPP,
            ));
        }

        let invite_id = guard.alloc_invite_id();
        let invite = CalendarInviteRecordLikeCpp {
            invite_id,
            event_id,
            invitee_guid,
            sender_guid,
            response_time_unix,
            status,
            rank,
            note: String::new(),
        };
        if !ev.is_guild_announcement() {
            guard.invite_to_event.insert(invite_id, event_id);
            guard
                .invites_by_event
                .entry(event_id)
                .or_default()
                .push(invite.clone());
        }
        Ok((ev, invite))
    }

    /// Update an invite's RSVP or moderator status (`CalendarHandler.cpp:416-488`).
    pub fn update_invite_status_like_cpp(
        &self,
        event_id: u64,
        invite_id: u64,
        new_status: u8,
        update_response_time: Option<i64>,
        check_locked: bool,
    ) -> Result<
        (CalendarEventRecordLikeCpp, CalendarInviteRecordLikeCpp),
        CalendarCommandErrorLikeCpp,
    > {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(ev) = guard.events.get(&event_id).cloned() else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
            ));
        };
        if check_locked && new_status != CALENDAR_STATUS_REMOVED_LIKE_CPP && ev.is_locked() {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_LOCKED_LIKE_CPP,
            ));
        }
        let Some(list) = guard.invites_by_event.get_mut(&event_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        let Some(inv) = list.iter_mut().find(|i| i.invite_id == invite_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        inv.status = new_status;
        if let Some(ts) = update_response_time {
            inv.response_time_unix = ts;
        }
        Ok((ev, inv.clone()))
    }

    /// Update an invite's moderator rank (`CalendarHandler.cpp:490-511`).
    pub fn update_invite_moderator_rank_like_cpp(
        &self,
        event_id: u64,
        invite_id: u64,
        new_rank: u8,
    ) -> Result<
        (CalendarEventRecordLikeCpp, CalendarInviteRecordLikeCpp),
        CalendarCommandErrorLikeCpp,
    > {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(ev) = guard.events.get(&event_id).cloned() else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
            ));
        };
        let Some(list) = guard.invites_by_event.get_mut(&event_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        let Some(inv) = list.iter_mut().find(|i| i.invite_id == invite_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        inv.rank = new_rank;
        Ok((ev, inv.clone()))
    }

    /// Remove a single invite from an event (`CalendarHandler.cpp:445-464`, `CalendarMgr.cpp:221-254`).
    pub fn remove_invite_like_cpp(
        &self,
        event_id: u64,
        invite_id: u64,
        target_guid: ObjectGuid,
    ) -> Result<
        (CalendarEventRecordLikeCpp, CalendarInviteRecordLikeCpp),
        CalendarCommandErrorLikeCpp,
    > {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let Some(ev) = guard.events.get(&event_id).cloned() else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        if ev.owner_guid == target_guid {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_DELETE_CREATOR_FAILED_LIKE_CPP,
            ));
        }
        let Some(list) = guard.invites_by_event.get_mut(&event_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        let Some(pos) = list.iter().position(|i| i.invite_id == invite_id) else {
            return Err(CalendarCommandErrorLikeCpp::new(
                CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
            ));
        };
        let removed = list.remove(pos);
        guard.invite_to_event.remove(&invite_id);
        guard.free_invite_id(invite_id);
        Ok((ev, removed))
    }

    /// Prune events older than 30 days (`CalendarMgr::DeleteOldEvents`, `CalendarMgr.h:136`).
    #[must_use]
    pub fn delete_old_events_like_cpp(&self, now_unix: i64) -> CalendarPrunedSummaryLikeCpp {
        let cutoff = now_unix.saturating_sub(CALENDAR_OLD_EVENTS_DELETION_SECS_LIKE_CPP);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let expired_ids: Vec<u64> = guard
            .events
            .iter()
            .filter(|(_, ev)| ev.date_unix < cutoff)
            .map(|(&id, _)| id)
            .collect();
        let mut summary = CalendarPrunedSummaryLikeCpp::default();
        for event_id in expired_ids {
            guard.events.remove(&event_id);
            guard.free_event_id(event_id);
            summary.deleted_event_ids.push(event_id);
            if let Some(invs) = guard.invites_by_event.remove(&event_id) {
                for inv in invs {
                    guard.invite_to_event.remove(&inv.invite_id);
                    guard.free_invite_id(inv.invite_id);
                    summary.deleted_invite_ids.push(inv.invite_id);
                }
            }
        }
        summary
    }

    /// Unconditionally restore a previously snapshotted event after a DB `PreCommitFailure`.
    pub fn restore_event_for_rollback_like_cpp(&self, event: CalendarEventRecordLikeCpp) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.events.insert(event.event_id, event);
    }

    /// Unconditionally restore a previously snapshotted invite after a DB `PreCommitFailure`.
    pub fn restore_invite_for_rollback_like_cpp(&self, invite: CalendarInviteRecordLikeCpp) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard
            .invite_to_event
            .insert(invite.invite_id, invite.event_id);
        let list = guard.invites_by_event.entry(invite.event_id).or_default();
        if let Some(existing) = list.iter_mut().find(|i| i.invite_id == invite.invite_id) {
            *existing = invite;
        } else {
            list.push(invite);
        }
    }

    /// Unconditionally remove an invite after a DB `PreCommitFailure` (even if invitee == owner).
    pub fn force_remove_invite_for_rollback_like_cpp(&self, event_id: u64, invite_id: u64) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if let Some(list) = guard.invites_by_event.get_mut(&event_id) {
            list.retain(|i| i.invite_id != invite_id);
        }
        guard.invite_to_event.remove(&invite_id);
        guard.free_invite_id(invite_id);
    }

    /// Clear all per-player creation cooldowns (for deterministic tests).
    pub fn clear_cooldowns_for_tests_like_cpp(&self) {
        self.inner
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .creation_cooldowns
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wow_time_pack_unpack_roundtrips_with_timezone_offset() {
        let utc_ts = 1_767_225_600i64; // 2026-01-01 00:00:00 UTC
        let tz_minutes = -300; // UTC-5
        let packed = wow_core::pack_session_wow_time(utc_ts, tz_minutes);
        let unpacked = unpack_wow_time_to_utc_unix_like_cpp(packed, tz_minutes);
        assert_eq!(unpacked, utc_ts);
    }

    #[test]
    fn calendar_registry_enforces_caps_cooldown_free_id_reuse_and_30d_pruning() {
        let reg = CalendarRegistryLikeCpp::new();
        let owner = ObjectGuid::create_player(1, 10);
        let guest = ObjectGuid::create_player(1, 20);
        let now = 1_800_000_000i64;

        // Past event rejected (`CALENDAR_ERROR_EVENT_PASSED`).
        let err = reg
            .create_event_like_cpp(
                owner,
                0,
                0,
                -1,
                now - 60,
                0,
                "Past".into(),
                String::new(),
                vec![],
                now,
            )
            .unwrap_err();
        assert_eq!(err.code, CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP);

        // Create event #1 with 1 invite -> pending = 1.
        let (ev1, invs1) = reg
            .create_event_like_cpp(
                owner,
                0,
                0,
                -1,
                now + 3600,
                0,
                "ICC25".into(),
                "Bring flasks".into(),
                vec![CalendarNewInviteSeedLikeCpp {
                    invitee_guid: guest,
                    status: CALENDAR_STATUS_INVITED_LIKE_CPP,
                    rank: CALENDAR_RANK_PLAYER_LIKE_CPP,
                }],
                now,
            )
            .unwrap();
        assert_eq!(ev1.event_id, 1);
        assert_eq!(invs1.len(), 1);
        assert_eq!(reg.get_player_num_pending(guest), 1);

        // Cooldown enforced within 5s.
        let cd_err = reg
            .create_event_like_cpp(
                owner,
                0,
                0,
                -1,
                now + 7200,
                0,
                "Spam".into(),
                String::new(),
                vec![],
                now + 2,
            )
            .unwrap_err();
        assert_eq!(cd_err.code, CALENDAR_ERROR_INTERNAL_LIKE_CPP);

        // After 5s cooldown, create event #2 then delete #1 -> event #3 reuses freed ID 1!
        let (ev2, _) = reg
            .create_event_like_cpp(
                owner,
                0,
                0,
                -1,
                now + 7200,
                0,
                "Ulduar".into(),
                String::new(),
                vec![],
                now + 6,
            )
            .unwrap();
        assert_eq!(ev2.event_id, 2);
        let _ = reg.remove_event_like_cpp(1).unwrap();
        assert_eq!(reg.get_player_num_pending(guest), 0);

        let (ev3, _) = reg
            .create_event_like_cpp(
                owner,
                0,
                0,
                -1,
                now + 10_800,
                0,
                "Naxx".into(),
                String::new(),
                vec![],
                now + 12,
            )
            .unwrap();
        assert_eq!(ev3.event_id, 1, "freed event ID 1 must be recycled");

        // 30-day stale pruning removes events older than 30 days.
        let pruned = reg
            .delete_old_events_like_cpp(now + CALENDAR_OLD_EVENTS_DELETION_SECS_LIKE_CPP + 20_000);
        assert_eq!(pruned.deleted_event_ids.len(), 2);
        assert!(reg.get_event(1).is_none());
        assert!(reg.get_event(2).is_none());
    }
}
