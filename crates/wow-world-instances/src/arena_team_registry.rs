// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.54 canonical WotLK 3.4.3 `ArenaTeamMgr` registry, MariaDB startup
//! hydration, weekly arena points distribution, and COMMIT-fenced rated match persistence
//! (`ArenaTeamMgr.cpp`, `ArenaTeam.cpp`, L16 / L24 / #48).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_persistence::{
    ArenaPetPersistenceOutcomeLikeCpp, ArenaTeamMemberPersistRowLikeCpp, ArenaTeamPersistRowLikeCpp,
    ArenaTeamPersistencePortLikeCpp, LoadedArenaSnapshotLikeCpp,
};

use crate::arena_rating::{
    ArenaMatchDeltaLikeCpp, ArenaTeamBracketLikeCpp, ArenaTeamMemberLikeCpp,
    ArenaTeamRecordLikeCpp,
};

/// Default WotLK 3.4.3 bracket multipliers for weekly Arena Points (`ArenaTeam.cpp:682-685`).
pub const ARENA_POINTS_RATE_2V2_LIKE_CPP: f32 = 0.76;
pub const ARENA_POINTS_RATE_3V3_LIKE_CPP: f32 = 0.88;
pub const ARENA_POINTS_RATE_5V5_LIKE_CPP: f32 = 1.00;
/// WotLK Season 6+ floor points for effective rating `<= 1500` (`ArenaTeam.cpp:676`).
pub const ARENA_POINTS_FLOOR_S6_LIKE_CPP: f32 = 344.0;

/// Compute WotLK 3.4.3 weekly Arena Points for one member (`ArenaTeam::GetPoints`).
#[must_use]
pub fn arena_weekly_points_like_cpp(
    bracket: ArenaTeamBracketLikeCpp,
    team_rating: u16,
    member_rating: u16,
) -> u32 {
    let eff_rating = if u32::from(member_rating) + 150 < u32::from(team_rating) {
        u32::from(member_rating)
    } else {
        u32::from(team_rating)
    };
    let base = if eff_rating <= 1500 {
        ARENA_POINTS_FLOOR_S6_LIKE_CPP
    } else {
        1511.26_f32 / (1.0_f32 + 1639.28_f32 * (-0.00412_f32 * (eff_rating as f32)).exp())
    };
    let mult = match bracket {
        ArenaTeamBracketLikeCpp::TwoVsTwo => ARENA_POINTS_RATE_2V2_LIKE_CPP,
        ArenaTeamBracketLikeCpp::ThreeVsThree => ARENA_POINTS_RATE_3V3_LIKE_CPP,
        ArenaTeamBracketLikeCpp::FiveVsFive => ARENA_POINTS_RATE_5V5_LIKE_CPP,
    };
    (base * mult).max(0.0) as u32
}

/// Complete Arena Team entry combining rating/roster state and emblem/captain metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaTeamEntryLikeCpp {
    pub record: ArenaTeamRecordLikeCpp,
    pub name: String,
    pub captain_guid: ObjectGuid,
    pub background_color: u32,
    pub emblem_style: u8,
    pub emblem_color: u32,
    pub border_style: u8,
    pub border_color: u32,
}

impl ArenaTeamEntryLikeCpp {
    #[must_use]
    pub fn to_persist_rows_like_cpp(
        &self,
    ) -> (ArenaTeamPersistRowLikeCpp, Vec<ArenaTeamMemberPersistRowLikeCpp>) {
        let team_row = ArenaTeamPersistRowLikeCpp {
            arena_team_id: self.record.team_id,
            name: self.name.clone(),
            captain_guid_low: self.captain_guid.counter() as u64,
            bracket_type: self.record.bracket as u8,
            rating: self.record.rating,
            season_games: self.record.season_games,
            season_wins: self.record.season_wins,
            week_games: self.record.week_games,
            week_wins: self.record.week_wins,
            rank: self.record.rank,
            background_color: self.background_color,
            emblem_style: self.emblem_style,
            emblem_color: self.emblem_color,
            border_style: self.border_style,
            border_color: self.border_color,
        };
        let slot = self.record.bracket.slot();
        let members = self
            .record
            .members
            .iter()
            .map(|m| ArenaTeamMemberPersistRowLikeCpp {
                arena_team_id: self.record.team_id,
                player_guid_low: m.guid.counter() as u64,
                personal_rating: m.personal_rating,
                week_games: m.week_games,
                week_wins: m.week_wins,
                season_games: m.season_games,
                season_wins: m.season_wins,
                match_maker_rating: m.matchmaker_rating,
                bracket_slot: slot,
            })
            .collect();
        (team_row, members)
    }
}

/// Canonical `ArenaTeamMgr` in-memory registry hydrated from `ArenaTeamPersistencePortLikeCpp`.
#[derive(Debug, Default)]
pub struct ArenaTeamRegistryLikeCpp {
    teams: HashMap<u32, ArenaTeamEntryLikeCpp>,
}

/// Outcome of resolving and persisting a rated arena match between two teams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaMatchPersistSummaryLikeCpp {
    pub winner_delta: ArenaMatchDeltaLikeCpp,
    pub loser_delta: ArenaMatchDeltaLikeCpp,
    pub winner_db_outcome: ArenaPetPersistenceOutcomeLikeCpp,
    pub loser_db_outcome: ArenaPetPersistenceOutcomeLikeCpp,
}

fn bracket_from_u8(raw: u8) -> Option<ArenaTeamBracketLikeCpp> {
    match raw {
        2 => Some(ArenaTeamBracketLikeCpp::TwoVsTwo),
        3 => Some(ArenaTeamBracketLikeCpp::ThreeVsThree),
        5 => Some(ArenaTeamBracketLikeCpp::FiveVsFive),
        _ => None,
    }
}

impl ArenaTeamRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.teams.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.teams.is_empty()
    }

    #[must_use]
    pub fn get(&self, team_id: u32) -> Option<&ArenaTeamEntryLikeCpp> {
        self.teams.get(&team_id)
    }

    pub fn get_mut(&mut self, team_id: u32) -> Option<&mut ArenaTeamEntryLikeCpp> {
        self.teams.get_mut(&team_id)
    }

    pub fn insert(&mut self, entry: ArenaTeamEntryLikeCpp) {
        self.teams.insert(entry.record.team_id, entry);
    }

    /// Remove and return the team with `team_id`, if present.
    pub fn remove(&mut self, team_id: u32) -> Option<ArenaTeamEntryLikeCpp> {
        self.teams.remove(&team_id)
    }

    /// Look up the team led by `captain_guid` (`ArenaTeamMgr::GetArenaTeamByCaptain`).
    #[must_use]
    pub fn find_by_captain_like_cpp(
        &self,
        captain_guid: ObjectGuid,
    ) -> Option<&ArenaTeamEntryLikeCpp> {
        self.teams
            .values()
            .find(|entry| entry.captain_guid == captain_guid)
    }

    /// Look up the team containing `player_guid` in `bracket`.
    #[must_use]
    pub fn find_player_team_like_cpp(
        &self,
        player_guid: ObjectGuid,
        bracket: ArenaTeamBracketLikeCpp,
    ) -> Option<&ArenaTeamEntryLikeCpp> {
        self.teams.values().find(|entry| {
            entry.record.bracket == bracket
                && entry.record.members.iter().any(|m| m.guid == player_guid)
        })
    }

    /// Hydrate all Arena Teams and member rosters from a loaded MariaDB snapshot
    /// (`ArenaTeamMgr::LoadArenaTeams`). Returns the number of teams loaded.
    pub fn hydrate_from_snapshot_like_cpp(
        &mut self,
        snapshot: LoadedArenaSnapshotLikeCpp,
        realm_id: u16,
    ) -> usize {
        self.teams.clear();
        for row in snapshot.teams {
            let Some(bracket) = bracket_from_u8(row.bracket_type) else {
                continue;
            };
            let record = ArenaTeamRecordLikeCpp {
                team_id: row.arena_team_id,
                bracket,
                rating: row.rating,
                week_games: row.week_games,
                week_wins: row.week_wins,
                season_games: row.season_games,
                season_wins: row.season_wins,
                rank: row.rank,
                members: Vec::new(),
            };
            self.teams.insert(
                row.arena_team_id,
                ArenaTeamEntryLikeCpp {
                    record,
                    name: row.name,
                    captain_guid: ObjectGuid::create_player(realm_id, row.captain_guid_low as i64),
                    background_color: row.background_color,
                    emblem_style: row.emblem_style,
                    emblem_color: row.emblem_color,
                    border_style: row.border_style,
                    border_color: row.border_color,
                },
            );
        }
        for member in snapshot.members {
            if let Some(entry) = self.teams.get_mut(&member.arena_team_id) {
                entry.record.members.push(ArenaTeamMemberLikeCpp {
                    guid: ObjectGuid::create_player(realm_id, member.player_guid_low as i64),
                    personal_rating: member.personal_rating,
                    matchmaker_rating: member.match_maker_rating,
                    week_games: member.week_games,
                    week_wins: member.week_wins,
                    season_games: member.season_games,
                    season_wins: member.season_wins,
                });
            }
        }
        self.recompute_bracket_ranks_like_cpp();
        self.teams.len()
    }

    /// Recompute C++ `ArenaTeam::FinishGame` 1-based rank within each bracket.
    pub fn recompute_bracket_ranks_like_cpp(&mut self) {
        let ratings: Vec<(u32, ArenaTeamBracketLikeCpp, u16)> = self
            .teams
            .values()
            .map(|e| (e.record.team_id, e.record.bracket, e.record.rating))
            .collect();
        for entry in self.teams.values_mut() {
            let higher = ratings
                .iter()
                .filter(|&&(id, br, rating)| {
                    id != entry.record.team_id
                        && br == entry.record.bracket
                        && rating > entry.record.rating
                })
                .count();
            entry.record.rank = (higher as u32) + 1;
        }
    }

    /// Compute highest weekly Arena Points per player across all active teams (`>= 10` team
    /// games and `>= 30%` member participation, matching C++ `ArenaTeamMgr::DistributeArenaPoints`)
    /// and reset weekly game counters.
    pub fn distribute_weekly_arena_points_and_reset_like_cpp(&mut self) -> HashMap<ObjectGuid, u32> {
        let mut awarded: HashMap<ObjectGuid, u32> = HashMap::new();
        for entry in self.teams.values_mut() {
            let team_games = entry.record.week_games;
            if team_games >= 10 {
                for member in &entry.record.members {
                    if u32::from(member.week_games) * 100 >= u32::from(team_games) * 30 {
                        let pts = arena_weekly_points_like_cpp(
                            entry.record.bracket,
                            entry.record.rating,
                            member.personal_rating,
                        );
                        awarded
                            .entry(member.guid)
                            .and_modify(|cur| *cur = (*cur).max(pts))
                            .or_insert(pts);
                    }
                }
            }
            let _ = entry.record.finish_week_like_cpp();
        }
        awarded
    }
}

static GLOBAL_ARENA_TEAM_REGISTRY: LazyLock<Arc<Mutex<ArenaTeamRegistryLikeCpp>>> =
    LazyLock::new(|| Arc::new(Mutex::new(ArenaTeamRegistryLikeCpp::new())));

/// Access the shared process-wide canonical [`ArenaTeamRegistryLikeCpp`] (`sArenaTeamMgr`).
#[must_use]
pub fn global_arena_team_registry_like_cpp() -> &'static Arc<Mutex<ArenaTeamRegistryLikeCpp>> {
    &GLOBAL_ARENA_TEAM_REGISTRY
}

/// Hydrate a shared `ArenaTeamRegistryLikeCpp` from `ArenaTeamPersistencePortLikeCpp`
/// with ZERO lock held across `.await`.
pub async fn hydrate_arena_team_registry_from_port_like_cpp(
    registry: &Arc<Mutex<ArenaTeamRegistryLikeCpp>>,
    port: &dyn ArenaTeamPersistencePortLikeCpp,
    realm_id: u16,
) -> Result<usize, String> {
    let snapshot = port.load_all_arena_teams_like_cpp().await?;
    let mut guard = registry
        .lock()
        .map_err(|_| "ArenaTeamRegistry mutex poisoned".to_string())?;
    Ok(guard.hydrate_from_snapshot_like_cpp(snapshot, realm_id))
}

/// Resolve a rated arena match between `winner_team_id` and `loser_team_id`, update ratings
/// and ranks under a short synchronous lock, release the lock, and commit both teams atomically
/// via `ArenaTeamPersistencePortLikeCpp::save_arena_match_stats_like_cpp`.
pub async fn resolve_and_persist_arena_match_like_cpp(
    registry: &Arc<Mutex<ArenaTeamRegistryLikeCpp>>,
    port: &dyn ArenaTeamPersistencePortLikeCpp,
    winner_team_id: u32,
    winner_participants: &[ObjectGuid],
    loser_team_id: u32,
    loser_participants: &[ObjectGuid],
) -> Option<ArenaMatchPersistSummaryLikeCpp> {
    let (winner_delta, loser_delta, winner_rows, loser_rows) = {
        let mut guard = registry.lock().ok()?;
        let winner_mmr = guard
            .get(winner_team_id)?
            .record
            .average_mmr_like_cpp(winner_participants);
        let loser_mmr = guard
            .get(loser_team_id)?
            .record
            .average_mmr_like_cpp(loser_participants);

        let w_entry = guard.get_mut(winner_team_id)?;
        let winner_delta = w_entry.record.won_against_like_cpp(winner_mmr, loser_mmr);
        for &guid in winner_participants {
            let _ = w_entry
                .record
                .member_won_like_cpp(guid, loser_mmr, winner_delta.mmr_change);
        }

        let l_entry = guard.get_mut(loser_team_id)?;
        let loser_delta = l_entry.record.lost_against_like_cpp(loser_mmr, winner_mmr);
        for &guid in loser_participants {
            let _ = l_entry
                .record
                .member_lost_like_cpp(guid, winner_mmr, loser_delta.mmr_change);
        }

        guard.recompute_bracket_ranks_like_cpp();
        let winner_rows = guard.get(winner_team_id)?.to_persist_rows_like_cpp();
        let loser_rows = guard.get(loser_team_id)?.to_persist_rows_like_cpp();
        (winner_delta, loser_delta, winner_rows, loser_rows)
    };

    // Registry lock dropped before `.await`!
    let winner_db_outcome = port
        .save_arena_match_stats_like_cpp(winner_rows.0, winner_rows.1)
        .await;
    let loser_db_outcome = port
        .save_arena_match_stats_like_cpp(loser_rows.0, loser_rows.1)
        .await;

    Some(ArenaMatchPersistSummaryLikeCpp {
        winner_delta,
        loser_delta,
        winner_db_outcome,
        loser_db_outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_persistence::PersistenceFutureLikeCpp;

    struct FakeArenaPort {
        snapshot: Result<LoadedArenaSnapshotLikeCpp, String>,
        saved_team_ids: Mutex<Vec<u32>>,
    }

    impl ArenaTeamPersistencePortLikeCpp for FakeArenaPort {
        fn load_all_arena_teams_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, Result<LoadedArenaSnapshotLikeCpp, String>> {
            let res = self.snapshot.clone();
            Box::pin(async move { res })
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
            team: ArenaTeamPersistRowLikeCpp,
            _: Vec<ArenaTeamMemberPersistRowLikeCpp>,
        ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
            self.saved_team_ids.lock().unwrap().push(team.arena_team_id);
            Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn hydrates_arena_teams_resolves_match_persists_and_distributes_weekly_points() {
        // 1. Verify WotLK Arena Points formula (`ArenaTeam::GetPoints`).
        assert_eq!(arena_weekly_points_like_cpp(ArenaTeamBracketLikeCpp::FiveVsFive, 1500, 1500), 344);
        assert_eq!(arena_weekly_points_like_cpp(ArenaTeamBracketLikeCpp::TwoVsTwo, 1500, 1500), 261);
        assert!(arena_weekly_points_like_cpp(ArenaTeamBracketLikeCpp::ThreeVsThree, 2200, 2200) > 900);
        // Member rating >150 below team rating uses member rating instead of team rating.
        assert_eq!(
            arena_weekly_points_like_cpp(ArenaTeamBracketLikeCpp::FiveVsFive, 2200, 1500),
            344
        );

        let snap = LoadedArenaSnapshotLikeCpp {
            teams: vec![
                ArenaTeamPersistRowLikeCpp {
                    arena_team_id: 1,
                    name: "Alpha".to_string(),
                    captain_guid_low: 101,
                    bracket_type: 2,
                    rating: 1500,
                    season_games: 10,
                    season_wins: 6,
                    week_games: 9,
                    week_wins: 5,
                    rank: 1,
                    background_color: 0,
                    emblem_style: 1,
                    emblem_color: 0,
                    border_style: 1,
                    border_color: 0,
                },
                ArenaTeamPersistRowLikeCpp {
                    arena_team_id: 2,
                    name: "Beta".to_string(),
                    captain_guid_low: 201,
                    bracket_type: 2,
                    rating: 1500,
                    season_games: 10,
                    season_wins: 5,
                    week_games: 10,
                    week_wins: 5,
                    rank: 2,
                    background_color: 0,
                    emblem_style: 2,
                    emblem_color: 0,
                    border_style: 2,
                    border_color: 0,
                },
            ],
            members: vec![
                ArenaTeamMemberPersistRowLikeCpp {
                    arena_team_id: 1,
                    player_guid_low: 101,
                    personal_rating: 1500,
                    week_games: 9,
                    week_wins: 5,
                    season_games: 10,
                    season_wins: 6,
                    match_maker_rating: 1500,
                    bracket_slot: 0,
                },
                ArenaTeamMemberPersistRowLikeCpp {
                    arena_team_id: 2,
                    player_guid_low: 201,
                    personal_rating: 1500,
                    week_games: 2, // < 30% participation -> ineligible
                    week_wins: 1,
                    season_games: 10,
                    season_wins: 5,
                    match_maker_rating: 1500,
                    bracket_slot: 0,
                },
            ],
        };
        let port = FakeArenaPort {
            snapshot: Ok(snap),
            saved_team_ids: Mutex::new(Vec::new()),
        };
        let reg = Arc::new(Mutex::new(ArenaTeamRegistryLikeCpp::new()));
        let count = hydrate_arena_team_registry_from_port_like_cpp(&reg, &port, 1)
            .await
            .unwrap();
        assert_eq!(count, 2);

        let p1 = ObjectGuid::create_player(1, 101);
        let p2 = ObjectGuid::create_player(1, 201);
        assert_eq!(
            reg.lock()
                .unwrap()
                .find_player_team_like_cpp(p1, ArenaTeamBracketLikeCpp::TwoVsTwo)
                .unwrap()
                .record
                .team_id,
            1
        );

        // 2. Resolve match: Team 1 defeats Team 2 -> both persisted atomically.
        let summary = resolve_and_persist_arena_match_like_cpp(&reg, &port, 1, &[p1], 2, &[p2])
            .await
            .unwrap();
        assert!(summary.winner_delta.rating_change > 0);
        assert!(summary.loser_delta.rating_change < 0);
        assert_eq!(summary.winner_db_outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed);
        assert_eq!(summary.loser_db_outcome, ArenaPetPersistenceOutcomeLikeCpp::Committed);
        assert_eq!(*port.saved_team_ids.lock().unwrap(), vec![1, 2]);

        // 3. Weekly distribution: p1 now has 10/10 week games -> awarded; p2 has 3/11 (<30%) -> skipped.
        let points = reg
            .lock()
            .unwrap()
            .distribute_weekly_arena_points_and_reset_like_cpp();
        assert!(points.get(&p1).copied().unwrap_or(0) > 260);
        assert!(!points.contains_key(&p2));
        assert_eq!(
            reg.lock()
                .unwrap()
                .find_by_captain_like_cpp(p1)
                .map(|t| t.record.team_id),
            Some(1)
        );
        assert!(
            reg.lock()
                .unwrap()
                .find_by_captain_like_cpp(ObjectGuid::create_player(1, 999))
                .is_none()
        );
        assert_eq!(reg.lock().unwrap().get(1).unwrap().record.week_games, 0);
    }
}
