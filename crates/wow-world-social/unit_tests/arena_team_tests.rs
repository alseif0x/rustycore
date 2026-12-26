// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session arena-team handler unit tests migrated out of `wow-world`
//! (`#1441` T2b) and extended for `3.4.3.54261` live Arena Team backend parity.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::WorldPacket;
use wow_packet::packets::track_a_social_pvp::{arena_team_command, arena_team_event};

use crate::test_host_support::SocialTestHost;
use crate::{
    ArenaTeamBackendLikeCpp, ArenaTeamMemberSnapshotLikeCpp, ArenaTeamSnapshotLikeCpp,
    send_arena_team_invite_like_cpp,
};

#[derive(Default)]
struct InMemoryArenaBackend {
    teams: Mutex<HashMap<u32, ArenaTeamSnapshotLikeCpp>>,
}

impl InMemoryArenaBackend {
    fn with_team(team: ArenaTeamSnapshotLikeCpp) -> Arc<Self> {
        let mut map = HashMap::new();
        map.insert(team.team_id, team);
        Arc::new(Self {
            teams: Mutex::new(map),
        })
    }
}

impl ArenaTeamBackendLikeCpp for InMemoryArenaBackend {
    fn get_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp> {
        self.teams.lock().unwrap().get(&team_id).cloned()
    }

    fn find_player_teams(&self, player_guid: ObjectGuid) -> Vec<ArenaTeamSnapshotLikeCpp> {
        self.teams
            .lock()
            .unwrap()
            .values()
            .filter(|t| t.members.iter().any(|m| m.guid == player_guid))
            .cloned()
            .collect()
    }

    fn add_member(
        &self,
        team_id: u32,
        member_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = self.teams.lock().unwrap();
        let team = guard.get_mut(&team_id)?;
        if !team.members.iter().any(|m| m.guid == member_guid) {
            team.members.push(ArenaTeamMemberSnapshotLikeCpp {
                guid: member_guid,
                personal_rating: 0,
                matchmaker_rating: 1500,
                week_games: 0,
                week_wins: 0,
                season_games: 0,
                season_wins: 0,
            });
        }
        Some(team.clone())
    }

    fn remove_member(
        &self,
        team_id: u32,
        member_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = self.teams.lock().unwrap();
        let team = guard.get_mut(&team_id)?;
        team.members.retain(|m| m.guid != member_guid);
        Some(team.clone())
    }

    fn set_captain(
        &self,
        team_id: u32,
        new_captain_guid: ObjectGuid,
    ) -> Option<ArenaTeamSnapshotLikeCpp> {
        let mut guard = self.teams.lock().unwrap();
        let team = guard.get_mut(&team_id)?;
        team.captain_guid = new_captain_guid;
        Some(team.clone())
    }

    fn disband_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp> {
        self.teams.lock().unwrap().remove(&team_id)
    }
}

fn two_guid_pkt(inviter: ObjectGuid, team: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&inviter);
    pkt.write_packed_guid(&team);
    pkt
}

fn sample_team(team_id: u32, captain: ObjectGuid) -> ArenaTeamSnapshotLikeCpp {
    ArenaTeamSnapshotLikeCpp {
        team_id,
        team_type: 2,
        name: "Gladiators".into(),
        captain_guid: captain,
        rating: 1850,
        week_games: 8,
        week_wins: 6,
        season_games: 24,
        season_wins: 18,
        rank: 5,
        background_color: 0xFF11_2233,
        emblem_style: 4,
        emblem_color: 0xFF44_5566,
        border_style: 2,
        border_color: 0xFF77_8899,
        members: vec![ArenaTeamMemberSnapshotLikeCpp {
            guid: captain,
            personal_rating: 1860,
            matchmaker_rating: 1900,
            week_games: 8,
            week_wins: 6,
            season_games: 24,
            season_wins: 18,
        }],
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
        }
    }
    out
}

fn set_invited_arena_team(host: &mut SocialTestHost, team_id: u32) {
    let mut hub = wow_world_core::session::HubMut {
        core: &mut host.core,
        catalogs: &mut host.catalogs,
        config: &mut host.config,
        fixtures: &mut host.fixtures,
    };
    host.social
        .set_represented_arena_team_id_invited_like_cpp(&mut hub, team_id);
}

#[tokio::test]
async fn arena_team_decline_clears_invited_arena_team_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    set_invited_arena_team(&mut host, 12_345);

    let inviter = ObjectGuid::create_player(1, 50);
    let team = ObjectGuid::create_guild(HighGuid::ArenaTeam, 1, 12_345);
    host.arena_team_cx()
        .handle_arena_team_decline(two_guid_pkt(inviter, team))
        .await;

    assert_eq!(
        host.social
            .represented_arena_team_id_invited_like_cpp(host.hub_ref()),
        0
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_accept_without_manager_preserves_invited_id_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    set_invited_arena_team(&mut host, 12_345);

    let inviter = ObjectGuid::create_player(1, 50);
    let team = ObjectGuid::create_guild(HighGuid::ArenaTeam, 1, 12_345);
    host.arena_team_cx()
        .handle_arena_team_accept(two_guid_pkt(inviter, team))
        .await;

    assert_eq!(
        host.social
            .represented_arena_team_id_invited_like_cpp(host.hub_ref()),
        12_345
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_leave_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);

    host.arena_team_cx().handle_arena_team_leave(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_remove_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let target = ObjectGuid::create_player(1, 99);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);
    pkt.write_packed_guid(&target);

    host.arena_team_cx().handle_arena_team_remove(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_disband_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);

    host.arena_team_cx().handle_arena_team_disband(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_leader_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let target = ObjectGuid::create_player(1, 100);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);
    pkt.write_packed_guid(&target);

    host.arena_team_cx().handle_arena_team_leader(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn query_arena_team_without_manager_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(77);

    host.arena_team_cx().handle_query_arena_team(pkt).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn arena_team_roster_unknown_team_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut request = WorldPacket::new_empty();
    request.write_uint32(1234);

    host.arena_team_cx().handle_arena_team_roster(request).await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn live_arena_team_query_roster_invite_and_lifecycle_emit_54261_wire_packets() {
    let (mut host, send_rx) = SocialTestHost::new();
    let captain = ObjectGuid::create_player(1, 501);
    let mate = ObjectGuid::create_player(1, 502);
    let team_id = 42;
    let team = sample_team(team_id, captain);
    let backend = InMemoryArenaBackend::with_team(team.clone());
    host.core.player_guid = Some(mate);

    // 1. Invite helper emits SMSG_ARENA_TEAM_INVITE (0x2761) on REALM.
    send_arena_team_invite_like_cpp(&host.core, captain, "Cap".into(), &team, mate);
    let invite_raw = send_rx.try_recv().expect("SMSG_ARENA_TEAM_INVITE");
    assert_eq!(
        u16::from_le_bytes([invite_raw[0], invite_raw[1]]),
        ServerOpcodes::ArenaTeamInvite as u16
    );

    // 2. CMSG_QUERY_ARENA_TEAM emits 0x2920 + 0x2764 for found team, 0x2920(None) for miss.
    let mut query_pkt = WorldPacket::new_empty();
    query_pkt.write_uint32(team_id);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_query_arena_team(query_pkt)
        .await;
    let ops = drain_opcodes(&send_rx);
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].0, ServerOpcodes::QueryArenaTeamResponse as u16);
    assert_eq!(ops[1].0, ServerOpcodes::ArenaTeamStats as u16);

    let mut miss_pkt = WorldPacket::new_empty();
    miss_pkt.write_uint32(9999);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_query_arena_team(miss_pkt)
        .await;
    let miss_raw = send_rx.try_recv().expect("query miss response");
    let mut mr = WorldPacket::from_bytes(&miss_raw);
    assert_eq!(
        mr.read_uint16().unwrap(),
        ServerOpcodes::QueryArenaTeamResponse as u16
    );
    assert_eq!(mr.read_uint32().unwrap(), 9999);
    assert!(!mr.read_bit().unwrap());

    // 3. CMSG_ARENA_TEAM_ACCEPT joins mate and emits Event(JOINED_SS) + Stats + Roster.
    set_invited_arena_team(&mut host, team_id);
    let team_guid = team.team_guid_like_cpp(1);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_accept(two_guid_pkt(captain, team_guid))
        .await;
    let join_ops = drain_opcodes(&send_rx);
    assert_eq!(join_ops.len(), 3);
    assert_eq!(join_ops[0].0, ServerOpcodes::ArenaTeamEvent as u16);
    assert_eq!(join_ops[0].1[2], arena_team_event::JOINED_SS);
    assert_eq!(join_ops[1].0, ServerOpcodes::ArenaTeamStats as u16);
    assert_eq!(join_ops[2].0, ServerOpcodes::ArenaTeamRoster as u16);
    assert_eq!(backend.get_team(team_id).unwrap().members.len(), 2);

    // 4. Non-captain disband emits ERR_PERMISSIONS via SMSG_ARENA_TEAM_COMMAND_RESULT (0x2763).
    let mut disband_pkt = WorldPacket::new_empty();
    disband_pkt.write_uint32(team_id);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_disband(disband_pkt)
        .await;
    let perm_raw = send_rx.try_recv().expect("permission error");
    assert_eq!(
        u16::from_le_bytes([perm_raw[0], perm_raw[1]]),
        ServerOpcodes::ArenaTeamCommandResult as u16
    );
    assert_eq!(perm_raw[3], arena_team_command::ERR_PERMISSIONS);

    // 5. Captain promotes mate (0x36BE), then captain removes/leaves cleanly.
    host.core.player_guid = Some(captain);
    let mut leader_pkt = WorldPacket::new_empty();
    leader_pkt.write_uint32(team_id);
    leader_pkt.write_packed_guid(&mate);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_leader(leader_pkt)
        .await;
    let lead_raw = send_rx.try_recv().expect("leader changed event");
    assert_eq!(
        u16::from_le_bytes([lead_raw[0], lead_raw[1]]),
        ServerOpcodes::ArenaTeamEvent as u16
    );
    assert_eq!(lead_raw[2], arena_team_event::LEADER_CHANGED_SSS);
    assert_eq!(backend.get_team(team_id).unwrap().captain_guid, mate);

    // 6. CMSG_ARENA_TEAM_ROSTER emits 0x2760 with 2 members.
    let mut roster_pkt = WorldPacket::new_empty();
    roster_pkt.write_uint32(team_id);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_roster(roster_pkt)
        .await;
    let roster_raw = send_rx.try_recv().expect("SMSG_ARENA_TEAM_ROSTER");
    assert_eq!(
        u16::from_le_bytes([roster_raw[0], roster_raw[1]]),
        ServerOpcodes::ArenaTeamRoster as u16
    );

    // 7. New captain (mate) removes former captain (0x36BC) then disbands (0x36BD).
    host.core.player_guid = Some(mate);
    let mut remove_pkt = WorldPacket::new_empty();
    remove_pkt.write_uint32(team_id);
    remove_pkt.write_packed_guid(&captain);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_remove(remove_pkt)
        .await;
    let rem_ops = drain_opcodes(&send_rx);
    assert_eq!(rem_ops[0].0, ServerOpcodes::ArenaTeamEvent as u16);
    assert_eq!(rem_ops[0].1[2], arena_team_event::REMOVE_SSS);
    assert_eq!(backend.get_team(team_id).unwrap().members.len(), 1);

    let mut leave_pkt = WorldPacket::new_empty();
    leave_pkt.write_uint32(team_id);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_leave(leave_pkt)
        .await;
    let leave_ops = drain_opcodes(&send_rx);
    assert_eq!(leave_ops[0].0, ServerOpcodes::ArenaTeamEvent as u16);
    assert_eq!(leave_ops[0].1[2], arena_team_event::DISBANDED_S);
    assert_eq!(leave_ops[1].0, ServerOpcodes::ArenaTeamCommandResult as u16);
    assert!(backend.get_team(team_id).is_none());
}

#[tokio::test]
async fn arena_team_roster_resolves_54261_bracket_slot_indices_0_1_2() {
    let (mut host, send_rx) = SocialTestHost::new();
    let captain = ObjectGuid::create_player(1, 701);
    let team = sample_team(1, captain); // team_id=1, 2v2 (team_type=2)
    let backend = InMemoryArenaBackend::with_team(team);
    host.core.player_guid = Some(captain);

    // Slot 0 (2v2) resolves team_id=1 even though request payload is 0.
    let mut slot0 = WorldPacket::new_empty();
    slot0.write_uint32(0);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_roster(slot0)
        .await;
    let raw = send_rx.try_recv().expect("2v2 roster for slot 0");
    let mut r = WorldPacket::from_bytes(&raw);
    assert_eq!(
        r.read_uint16().unwrap(),
        ServerOpcodes::ArenaTeamRoster as u16
    );
    assert_eq!(r.read_uint32().unwrap(), 1); // team_id
    assert_eq!(r.read_uint32().unwrap(), 2); // team_size (2v2)

    // Slot 1 (3v3) is empty for this player and must NOT mis-match team_id=1!
    let mut slot1 = WorldPacket::new_empty();
    slot1.write_uint32(1);
    host.arena_team_cx()
        .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
        .handle_arena_team_roster(slot1)
        .await;
    assert!(send_rx.try_recv().is_err());
}
