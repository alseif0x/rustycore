// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Track A PvP inspection & Arena crowd-control spell handlers (`3.4.3.54261`):
//! - `CMSG_INSPECT_PVP` (`0x36A3`) -> `SMSG_INSPECT_PVP` (`0x2722`, `REALM`)
//! - `CMSG_REQUEST_CROWD_CONTROL_SPELL` (`0x352A`) ->
//!   `SMSG_ARENA_CROWD_CONTROL_SPELL_RESULT` (`0x2632`, `INSTANCE`)

use tracing::warn;
use wow_entities::Player;
use wow_packet::packets::track_a_pet_pvp::{
    ArenaCrowdControlSpellResultPkt, InspectPvpArenaTeamPkt, InspectPvpRequestPkt,
    InspectPvpResponsePkt, RequestCrowdControlSpellPkt,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::canonical_player_access::{
    inspect_pvp_brackets_like_cpp, with_canonical_player_at_like_cpp,
};
use wow_world_core::session::directory::online_who_players_from_core_like_cpp;

use crate::arena_team_handlers::ArenaTeamHandlerCxLikeCpp;

/// WotLK 3.4.3 PvP crowd-control break spell IDs returned by
/// `SMSG_ARENA_CROWD_CONTROL_SPELL_RESULT` (`0x2632`).
pub const SPELL_PVP_TRINKET_LIKE_CPP: i32 = 42_292;
pub const SPELL_EVERY_MAN_FOR_HIMSELF_LIKE_CPP: i32 = 59_752;
pub const SPELL_WILL_OF_THE_FORSAKEN_LIKE_CPP: i32 = 7_744;
pub const SPELL_ESCAPE_ARTIST_LIKE_CPP: i32 = 20_589;

const CROWD_CONTROL_BREAK_SPELLS_LIKE_CPP: [i32; 4] = [
    SPELL_PVP_TRINKET_LIKE_CPP,
    SPELL_EVERY_MAN_FOR_HIMSELF_LIKE_CPP,
    SPELL_WILL_OF_THE_FORSAKEN_LIKE_CPP,
    SPELL_ESCAPE_ARTIST_LIKE_CPP,
];

/// Resolve a canonical player's active PvP CC-break spell ID (`0` if none known).
#[must_use]
pub fn resolve_crowd_control_spell_for_player_like_cpp(player: &Player) -> i32 {
    let runtime = player.spell_runtime_like_cpp();
    for spell_id in CROWD_CONTROL_BREAK_SPELLS_LIKE_CPP {
        if runtime.rows_like_cpp().contains_key(&spell_id)
            || runtime.known_spells_like_cpp().contains(&spell_id)
        {
            return spell_id;
        }
    }
    0
}

impl<'a> ArenaTeamHandlerCxLikeCpp<'a> {
    /// `CMSG_INSPECT_PVP` (`0x36A3`) -> `SMSG_INSPECT_PVP` (`0x2722`, `REALM`).
    pub async fn handle_inspect_pvp(&mut self, mut pkt: WorldPacket) {
        let req = match InspectPvpRequestPkt::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "InspectPvp parse failed: {error}"
                );
                return;
            }
        };
        if req.target_guid.is_empty() {
            return;
        }

        let core = self.hub.shared().core;
        let brackets = inspect_pvp_brackets_like_cpp(req.target_guid).to_vec();
        let arena_teams = self
            .backend_like_cpp()
            .map(|backend| {
                backend
                    .find_player_teams(req.target_guid)
                    .into_iter()
                    .take(3)
                    .map(|team| {
                        let member = team.members.iter().find(|m| m.guid == req.target_guid);
                        InspectPvpArenaTeamPkt {
                            team_guid: team.team_guid_like_cpp(core.realm_id),
                            team_id: team.team_id,
                            rating: u32::from(team.rating),
                            games_played: u32::from(
                                member.map_or(team.season_games, |m| m.season_games),
                            ),
                            games_won: u32::from(
                                member.map_or(team.season_wins, |m| m.season_wins),
                            ),
                            personal_rating: u32::from(
                                member.map_or(team.rating, |m| m.personal_rating),
                            ),
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        core.send_packet_realm(&InspectPvpResponsePkt {
            client_guid: req.target_guid,
            brackets,
            arena_teams,
        });
    }

    /// `CMSG_REQUEST_CROWD_CONTROL_SPELL` (`0x352A`) ->
    /// `SMSG_ARENA_CROWD_CONTROL_SPELL_RESULT` (`0x2632`, `INSTANCE`).
    pub async fn handle_request_crowd_control_spell(&mut self, mut pkt: WorldPacket) {
        let req = match RequestCrowdControlSpellPkt::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "RequestCrowdControlSpell parse failed: {error}"
                );
                return;
            }
        };
        if req.player_guid.is_empty() {
            return;
        }

        let core = self.hub.shared().core;
        let spell_id = if core.player_guid() == Some(req.player_guid) {
            core.with_owned_player_like_cpp(resolve_crowd_control_spell_for_player_like_cpp)
                .unwrap_or(0)
        } else {
            let online = online_who_players_from_core_like_cpp(core);
            online
                .into_iter()
                .find(|w| w.guid == req.player_guid)
                .and_then(|who| {
                    let mgr = core.canonical_map_manager.as_ref()?;
                    with_canonical_player_at_like_cpp(
                        mgr,
                        req.player_guid,
                        u32::from(who.map_id),
                        who.instance_id,
                        resolve_crowd_control_spell_for_player_like_cpp,
                    )
                })
                .unwrap_or(0)
        };

        core.send_packet(&ArenaCrowdControlSpellResultPkt {
            player_guid: req.player_guid,
            spell_id,
            second_value: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use wow_constants::ServerOpcodes;
    use wow_core::{ObjectGuid, Position};
    use wow_entities::{Player, PlayerSpellRuntimeState};
    use wow_map::{MapKey, MapManager};
    use wow_packet::WorldPacket;

    use super::*;
    use crate::arena_team_handlers::{
        ArenaTeamBackendLikeCpp, ArenaTeamMemberSnapshotLikeCpp, ArenaTeamSnapshotLikeCpp,
    };
    use crate::test_host_support::SocialTestHost;

    struct StaticArenaBackend(ArenaTeamSnapshotLikeCpp);

    impl ArenaTeamBackendLikeCpp for StaticArenaBackend {
        fn get_team(&self, team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp> {
            (self.0.team_id == team_id).then(|| self.0.clone())
        }

        fn find_player_teams(&self, player_guid: ObjectGuid) -> Vec<ArenaTeamSnapshotLikeCpp> {
            if self.0.members.iter().any(|m| m.guid == player_guid) {
                vec![self.0.clone()]
            } else {
                Vec::new()
            }
        }

        fn add_member(
            &self,
            _team_id: u32,
            _member_guid: ObjectGuid,
        ) -> Option<ArenaTeamSnapshotLikeCpp> {
            None
        }

        fn remove_member(
            &self,
            _team_id: u32,
            _member_guid: ObjectGuid,
        ) -> Option<ArenaTeamSnapshotLikeCpp> {
            None
        }

        fn set_captain(
            &self,
            _team_id: u32,
            _new_captain_guid: ObjectGuid,
        ) -> Option<ArenaTeamSnapshotLikeCpp> {
            None
        }

        fn disband_team(&self, _team_id: u32) -> Option<ArenaTeamSnapshotLikeCpp> {
            None
        }
    }

    #[tokio::test]
    async fn inspect_pvp_emits_54261_brackets_and_arena_teams_and_ignores_empty_guid() {
        let (mut host, send_rx) = SocialTestHost::new();
        let target_guid = ObjectGuid::create_player(1, 701);
        let backend = Arc::new(StaticArenaBackend(ArenaTeamSnapshotLikeCpp {
            team_id: 90,
            team_type: 2,
            name: "Gladiators".into(),
            captain_guid: target_guid,
            rating: 2100,
            week_games: 10,
            week_wins: 8,
            season_games: 40,
            season_wins: 30,
            rank: 3,
            background_color: 0,
            emblem_style: 0,
            emblem_color: 0,
            border_style: 0,
            border_color: 0,
            members: vec![ArenaTeamMemberSnapshotLikeCpp {
                guid: target_guid,
                personal_rating: 2125,
                matchmaker_rating: 2150,
                week_games: 10,
                week_wins: 8,
                season_games: 40,
                season_wins: 30,
            }],
        }));

        // Empty GUID is silently ignored.
        let mut empty_req = WorldPacket::new_empty();
        empty_req.write_packed_guid(&ObjectGuid::EMPTY);
        host.arena_team_cx()
            .with_backend_like_cpp(Arc::clone(&backend) as Arc<dyn ArenaTeamBackendLikeCpp>)
            .handle_inspect_pvp(empty_req)
            .await;
        assert!(send_rx.try_recv().is_err());

        // Valid target emits SMSG_INSPECT_PVP (0x2722) with 7 brackets + 1 arena team.
        let mut req = WorldPacket::new_empty();
        req.write_packed_guid(&target_guid);
        host.arena_team_cx()
            .with_backend_like_cpp(backend)
            .handle_inspect_pvp(req)
            .await;

        let raw = send_rx.try_recv().expect("SMSG_INSPECT_PVP emitted");
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(r.read_uint16().unwrap(), ServerOpcodes::InspectPvp as u16);
        assert_eq!(r.read_packed_guid().unwrap(), target_guid);
        assert_eq!(r.read_uint32().unwrap(), 7);
        assert_eq!(r.read_bits(2).unwrap(), 1);
        r.reset_bits();
        for _ in 0..7 {
            let _ = r.read_uint8().unwrap();
            for _ in 0..17 {
                let _ = r.read_int32().unwrap();
            }
            let _ = r.read_bit().unwrap();
            r.reset_bits();
        }
        let team_guid = r.read_packed_guid().unwrap();
        assert_eq!(team_guid.counter(), 90);
        assert_eq!(r.read_uint32().unwrap(), 90);
        assert_eq!(r.read_uint32().unwrap(), 2100);
        assert_eq!(r.read_uint32().unwrap(), 40);
        assert_eq!(r.read_uint32().unwrap(), 30);
        assert_eq!(r.read_uint32().unwrap(), 2125);
        assert_eq!(r.remaining(), 0);
    }

    #[tokio::test]
    async fn request_crowd_control_spell_resolves_known_cc_break_spell_and_handles_missing() {
        let (mut host, send_rx) = SocialTestHost::new();
        let mut mgr = MapManager::new(300_000, 10);
        mgr.create_world_map(0, 0);
        let player_guid = ObjectGuid::create_player(1, 702);
        let mut player = Player::new(Some(702), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        let mut spell_runtime = PlayerSpellRuntimeState::default();
        spell_runtime.replace_known_spells_and_rows_like_cpp(
            vec![SPELL_EVERY_MAN_FOR_HIMSELF_LIKE_CPP],
            BTreeMap::new(),
        );
        player.replace_spell_runtime_like_cpp(spell_runtime);
        let handle = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(handle, MapKey::new(0, 0), Position::default())
            .unwrap();
        host.core.canonical_map_manager = Some(Arc::new(Mutex::new(mgr)));
        host.core.player_guid = Some(player_guid);
        host.core.player_handle_like_cpp = Some(handle);

        let mut req = WorldPacket::new_empty();
        req.write_packed_guid(&player_guid);
        host.arena_team_cx()
            .handle_request_crowd_control_spell(req)
            .await;

        let raw = send_rx
            .try_recv()
            .expect("SMSG_ARENA_CROWD_CONTROL_SPELL_RESULT emitted");
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::ArenaCrowdControlSpellResult as u16
        );
        assert_eq!(r.read_packed_guid().unwrap(), player_guid);
        assert_eq!(
            r.read_int32().unwrap(),
            SPELL_EVERY_MAN_FOR_HIMSELF_LIKE_CPP
        );
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.remaining(), 0);

        // Unknown target returns spell_id = 0 cleanly.
        let other = ObjectGuid::create_player(1, 999);
        let mut other_req = WorldPacket::new_empty();
        other_req.write_packed_guid(&other);
        host.arena_team_cx()
            .handle_request_crowd_control_spell(other_req)
            .await;
        let raw2 = send_rx.try_recv().expect("fallback CC response");
        let mut r2 = WorldPacket::from_bytes(&raw2);
        let _ = r2.read_uint16().unwrap();
        assert_eq!(r2.read_packed_guid().unwrap(), other);
        assert_eq!(r2.read_int32().unwrap(), 0);
        assert_eq!(r2.read_int32().unwrap(), 0);
    }
}
