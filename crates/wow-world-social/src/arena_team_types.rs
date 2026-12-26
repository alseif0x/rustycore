// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared Arena Team snapshot types, process-wide backend bridge, and invite
//! delivery helper (`3.4.3.54261`, Track A Hold 4).

use std::sync::{Arc, OnceLock};

use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::battleground_status::ArenaTeamStats;
use wow_packet::packets::track_a_social_pvp::{
    ArenaTeamInvitePkt, QueryArenaTeamResponseData, QueryArenaTeamResponsePkt,
};
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp;

/// C++ `ERR_ARENA_TEAM_LEADER_LEAVE_S` (`ArenaTeam.h`: captain cannot leave while others remain).
pub const ERR_ARENA_TEAM_LEADER_LEAVE_S_LIKE_CPP: u8 = 0x0E;
/// C++ `ERR_ARENA_TEAM_INVITE_SS` decline feedback error code (`ArenaTeam.h`).
pub const ERR_ARENA_TEAM_DECLINED_INVITE_LIKE_CPP: u8 = 0x06;

/// Snapshot of one Arena Team member owned by [`ArenaTeamBackendLikeCpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaTeamMemberSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub personal_rating: u16,
    pub matchmaker_rating: u16,
    pub week_games: u16,
    pub week_wins: u16,
    pub season_games: u16,
    pub season_wins: u16,
}

/// Snapshot of one Arena Team owned by [`ArenaTeamBackendLikeCpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaTeamSnapshotLikeCpp {
    pub team_id: u32,
    pub team_type: u8,
    pub name: String,
    pub captain_guid: ObjectGuid,
    pub rating: u16,
    pub week_games: u16,
    pub week_wins: u16,
    pub season_games: u16,
    pub season_wins: u16,
    pub rank: u32,
    pub background_color: u32,
    pub emblem_style: u8,
    pub emblem_color: u32,
    pub border_style: u8,
    pub border_color: u32,
    pub members: Vec<ArenaTeamMemberSnapshotLikeCpp>,
}

impl ArenaTeamSnapshotLikeCpp {
    /// Construct the canonical `HighGuid::ArenaTeam` GUID for `realm_id`.
    #[must_use]
    pub fn team_guid_like_cpp(&self, realm_id: u16) -> ObjectGuid {
        ObjectGuid::create_guild(HighGuid::ArenaTeam, realm_id, i64::from(self.team_id))
    }

    /// WotLK max roster size for a bracket (`2v2 -> 4`, `3v3 -> 6`, `5v5 -> 10`).
    #[must_use]
    pub const fn max_members_like_cpp(&self) -> usize {
        (self.team_type as usize) * 2
    }

    /// Build `SMSG_ARENA_TEAM_STATS` (`0x2764`).
    #[must_use]
    pub fn to_stats_pkt_like_cpp(&self) -> ArenaTeamStats {
        ArenaTeamStats {
            team_id: self.team_id,
            rating: u32::from(self.rating),
            week_games: u32::from(self.week_games),
            week_wins: u32::from(self.week_wins),
            season_games: u32::from(self.season_games),
            season_wins: u32::from(self.season_wins),
            rank: self.rank,
        }
    }

    /// Build `SMSG_QUERY_ARENA_TEAM_RESPONSE` (`0x2920`) for a found team.
    #[must_use]
    pub fn to_query_response_pkt_like_cpp(&self) -> QueryArenaTeamResponsePkt {
        QueryArenaTeamResponsePkt {
            team_id: self.team_id,
            data: Some(QueryArenaTeamResponseData {
                team_id: self.team_id,
                team_size: u32::from(self.team_type),
                background_color: self.background_color,
                emblem_style: u32::from(self.emblem_style),
                emblem_color: self.emblem_color,
                border_style: u32::from(self.border_style),
                border_color: self.border_color,
                name: self.name.clone(),
            }),
        }
    }

    /// Return all member GUIDs currently on this team.
    #[must_use]
    pub fn member_guids_like_cpp(&self) -> Vec<ObjectGuid> {
        self.members.iter().map(|m| m.guid).collect()
    }
}

/// Process-wide Arena Team registry bridge installed by `wow-world` without
/// introducing a Cargo dependency from `wow-world-social` to `wow-world-instances`.
pub trait ArenaTeamBackendLikeCpp: Send + Sync {
    fn get_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp>;
    fn find_player_teams(&self, player_guid: ObjectGuid) -> Vec<ArenaTeamSnapshotLikeCpp>;
    fn add_member(&self, team_id: u32, member_guid: ObjectGuid)
    -> Option<ArenaTeamSnapshotLikeCpp>;
    fn remove_member(
        &self,
        team_id: u32,
        member_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp>;
    fn set_captain(
        &self,
        team_id: u32,
        new_captain_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp>;
    fn disband_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp>;
}

static ARENA_TEAM_BACKEND: OnceLock<Arc<dyn ArenaTeamBackendLikeCpp>> = OnceLock::new();

/// Install the process-wide live [`ArenaTeamBackendLikeCpp`] adapter (idempotent).
pub fn install_arena_team_backend_like_cpp(backend: Arc<dyn ArenaTeamBackendLikeCpp>) {
    let _ = ARENA_TEAM_BACKEND.set(backend);
}

/// Read the registered process-wide [`ArenaTeamBackendLikeCpp`], if any.
#[must_use]
pub(crate) fn arena_team_backend_like_cpp() -> Option<Arc<dyn ArenaTeamBackendLikeCpp>> {
    ARENA_TEAM_BACKEND.get().cloned()
}

/// Send `SMSG_ARENA_TEAM_INVITE` (`0x2761`, `REALM`) to an invited player.
pub fn send_arena_team_invite_like_cpp(
    core: &SessionCore,
    inviter_guid: ObjectGuid,
    inviter_name: String,
    team: &ArenaTeamSnapshotLikeCpp,
    target_guid: ObjectGuid,
) {
    let pkt = ArenaTeamInvitePkt {
        inviter_guid,
        inviter_virtual_realm: core.virtual_realm_address(),
        team_guid: team.team_guid_like_cpp(core.realm_id),
        inviter_name,
        team_name: team.name.clone(),
    };
    let bytes = pkt.to_bytes();
    if !send_realm_packet_to_guids_from_core_like_cpp(core, &[target_guid], &bytes)
        && core.player_guid() == Some(target_guid)
    {
        core.send_raw_packet_realm(&bytes);
    }
}
