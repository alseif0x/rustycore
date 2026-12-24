// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Calendar startup hydration, row conversion, packed-time, and COMMIT-fence helpers
//! (Wave P2.204 / `#48`).

use tracing::warn;
use wow_core::{ObjectGuid, pack_session_wow_time};
use wow_persistence::{
    CalendarEventPersistRowLikeCpp, CalendarInvitePersistRowLikeCpp,
    CalendarPersistenceOutcomeLikeCpp, LoadedCalendarSnapshotLikeCpp,
};
use wow_social::calendar::{
    CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP, CALENDAR_FLAG_WITHOUT_INVITES_LIKE_CPP,
    CalendarEventRecordLikeCpp, CalendarInviteRecordLikeCpp, CalendarRegistryLikeCpp,
};
use wow_social::guild::GuildRegistry;

/// Hydrate canonical [`CalendarRegistryLikeCpp`] from a startup DB snapshot
/// (`CalendarMgr::LoadFromDB`, resolving guild IDs from `GuildRegistry` per `CalendarMgr.cpp:92-93`).
#[must_use]
pub fn hydrate_calendar_registry_from_snapshot_like_cpp(
    registry: &CalendarRegistryLikeCpp,
    guild_registry: &GuildRegistry,
    snapshot: LoadedCalendarSnapshotLikeCpp,
    realm_id: u16,
) -> (usize, usize) {
    let events = snapshot
        .events
        .into_iter()
        .map(|row| {
            let owner_guid = ObjectGuid::create_player(realm_id, row.owner_guid_low as i64);
            let guild_scoped = (row.flags
                & (CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP | CALENDAR_FLAG_WITHOUT_INVITES_LIKE_CPP))
                != 0;
            let guild_id = if guild_scoped {
                guild_registry.guild_id_for_player(&owner_guid).unwrap_or(0)
            } else {
                0
            };
            CalendarEventRecordLikeCpp {
                event_id: row.event_id,
                owner_guid,
                guild_id,
                event_type: row.event_type,
                texture_id: row.texture_id,
                date_unix: row.date_unix,
                flags: row.flags,
                title: row.title,
                description: row.description,
                lock_date_unix: row.lock_date_unix,
            }
        })
        .collect();
    let invites = snapshot
        .invites
        .into_iter()
        .map(|row| CalendarInviteRecordLikeCpp {
            invite_id: row.invite_id,
            event_id: row.event_id,
            invitee_guid: ObjectGuid::create_player(realm_id, row.invitee_guid_low as i64),
            sender_guid: ObjectGuid::create_player(realm_id, row.sender_guid_low as i64),
            response_time_unix: row.response_time_unix,
            status: row.status,
            rank: row.moderation_rank,
            note: row.note,
        })
        .collect();
    registry.hydrate_from_records_like_cpp(events, invites)
}

pub(crate) fn event_to_persist_row(
    ev: &CalendarEventRecordLikeCpp,
) -> CalendarEventPersistRowLikeCpp {
    CalendarEventPersistRowLikeCpp {
        event_id: ev.event_id,
        owner_guid_low: ev.owner_guid.counter().max(0) as u64,
        title: ev.title.clone(),
        description: ev.description.clone(),
        event_type: ev.event_type,
        texture_id: ev.texture_id,
        date_unix: ev.date_unix,
        flags: ev.flags,
        lock_date_unix: ev.lock_date_unix,
    }
}

pub(crate) fn invite_to_persist_row(
    inv: &CalendarInviteRecordLikeCpp,
) -> CalendarInvitePersistRowLikeCpp {
    CalendarInvitePersistRowLikeCpp {
        invite_id: inv.invite_id,
        event_id: inv.event_id,
        invitee_guid_low: inv.invitee_guid.counter().max(0) as u64,
        sender_guid_low: inv.sender_guid.counter().max(0) as u64,
        status: inv.status,
        response_time_unix: inv.response_time_unix,
        moderation_rank: inv.rank,
        note: inv.note.clone(),
    }
}

pub(crate) fn pack_calendar_time(unix_secs: i64, tz_offset_minutes: i32) -> u32 {
    if unix_secs <= 0 {
        0
    } else {
        pack_session_wow_time(unix_secs, tz_offset_minutes)
    }
}

/// Classify a COMMIT-fenced DB outcome: returns `true` when the operation should proceed
/// (`Committed` or fail-closed `UnknownCommit`), or `false` on `PreCommitFailure` (caller rolls back).
pub(crate) fn accept_or_rollback_outcome(
    op: &str,
    id: u64,
    outcome: CalendarPersistenceOutcomeLikeCpp,
) -> bool {
    match outcome {
        CalendarPersistenceOutcomeLikeCpp::Committed => true,
        CalendarPersistenceOutcomeLikeCpp::PreCommitFailure(reason) => {
            warn!(op, id, error = %reason, "Calendar persistence pre-commit failed; rolling back");
            false
        }
        CalendarPersistenceOutcomeLikeCpp::UnknownCommit(reason) => {
            warn!(op, id, error = %reason, "Calendar persistence outcome unknown; preserving committed state");
            true
        }
    }
}
