// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide bridge connecting `wow-world-social` arena-team and PvP
//! handlers to the canonical `wow-world-instances` arena-team registry without
//! adding a direct crate dependency.

use std::sync::{Arc, Once};

use wow_core::ObjectGuid;
use wow_world_instances::{
    ArenaTeamEntryLikeCpp, ArenaTeamMemberLikeCpp, global_arena_team_registry_like_cpp,
};
use wow_world_social::{
    ArenaTeamBackendLikeCpp, ArenaTeamMemberSnapshotLikeCpp, ArenaTeamSnapshotLikeCpp,
};

fn entry_to_arena_snapshot_like_cpp(entry: &ArenaTeamEntryLikeCpp) -> ArenaTeamSnapshotLikeCpp {
    ArenaTeamSnapshotLikeCpp {
        team_id: entry.record.team_id,
        team_type: entry.record.bracket as u8,
        name: entry.name.clone(),
        captain_guid: entry.captain_guid,
        rating: entry.record.rating,
        week_games: entry.record.week_games,
        week_wins: entry.record.week_wins,
        season_games: entry.record.season_games,
        season_wins: entry.record.season_wins,
        rank: entry.record.rank,
        background_color: entry.background_color,
        emblem_style: entry.emblem_style,
        emblem_color: entry.emblem_color,
        border_style: entry.border_style,
        border_color: entry.border_color,
        members: entry
            .record
            .members
            .iter()
            .map(|m| ArenaTeamMemberSnapshotLikeCpp {
                guid: m.guid,
                personal_rating: m.personal_rating,
                matchmaker_rating: m.matchmaker_rating,
                week_games: m.week_games,
                week_wins: m.week_wins,
                season_games: m.season_games,
                season_wins: m.season_wins,
            })
            .collect(),
    }
}

struct GlobalArenaTeamBackendAdapterLikeCpp;

impl ArenaTeamBackendLikeCpp for GlobalArenaTeamBackendAdapterLikeCpp {
    fn get_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp> {
        let guard = global_arena_team_registry_like_cpp().lock().ok()?;
        guard.get(team_id).map(entry_to_arena_snapshot_like_cpp)
    }

    fn find_player_teams(&self, player_guid: ObjectGuid) -> Vec<ArenaTeamSnapshotLikeCpp> {
        let Ok(guard) = global_arena_team_registry_like_cpp().lock() else {
            return Vec::new();
        };
        guard
            .all_teams_like_cpp()
            .filter(|entry| entry.record.members.iter().any(|m| m.guid == player_guid))
            .map(entry_to_arena_snapshot_like_cpp)
            .collect()
    }

    fn add_member(
        &self,
        team_id: u32,
        member_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = global_arena_team_registry_like_cpp().lock().ok()?;
        let entry = guard.get_mut(team_id)?;
        if !entry.record.members.iter().any(|m| m.guid == member_guid) {
            entry
                .record
                .members
                .push(ArenaTeamMemberLikeCpp::new_like_cpp(member_guid));
        }
        Some(entry_to_arena_snapshot_like_cpp(entry))
    }

    fn remove_member(
        &self,
        team_id: u32,
        member_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = global_arena_team_registry_like_cpp().lock().ok()?;
        let entry = guard.get_mut(team_id)?;
        entry.record.members.retain(|m| m.guid != member_guid);
        Some(entry_to_arena_snapshot_like_cpp(entry))
    }

    fn set_captain(
        &self,
        team_id: u32,
        new_captain_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = global_arena_team_registry_like_cpp().lock().ok()?;
        let entry = guard.get_mut(team_id)?;
        entry.captain_guid = new_captain_guid;
        Some(entry_to_arena_snapshot_like_cpp(entry))
    }

    fn disband_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = global_arena_team_registry_like_cpp().lock().ok()?;
        let removed = guard.remove(team_id)?;
        guard.recompute_bracket_ranks_like_cpp();
        Some(entry_to_arena_snapshot_like_cpp(&removed))
    }
}

static REGISTER_ARENA_TEAM_BACKEND_ONCE: Once = Once::new();

pub(crate) fn ensure_registered_like_cpp() {
    REGISTER_ARENA_TEAM_BACKEND_ONCE.call_once(|| {
        wow_world_social::install_arena_team_backend_like_cpp(Arc::new(
            GlobalArenaTeamBackendAdapterLikeCpp,
        ));
    });
}
