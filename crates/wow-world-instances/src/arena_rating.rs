// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.20 WotLK 3.4.3 Arena rating, Matchmaker Rating (MMR), and
//! team/member match lifecycle engine (`ArenaTeam.cpp:505-775`, L16 / #48).

use wow_core::ObjectGuid;

/// C++ `CONFIG_ARENA_START_RATING` default (`World.cpp:1351`).
pub const ARENA_START_RATING_LIKE_CPP: u16 = 0;
/// C++ `CONFIG_ARENA_START_MATCHMAKER_RATING` default (`World.cpp:1353`).
pub const ARENA_START_MMR_LIKE_CPP: u16 = 1500;
/// C++ `CONFIG_ARENA_WIN_RATING_MODIFIER_1` default (`World.cpp:1356`).
pub const ARENA_WIN_RATING_MODIFIER_1_LIKE_CPP: f32 = 48.0;
/// C++ `CONFIG_ARENA_WIN_RATING_MODIFIER_2` default (`World.cpp:1357`).
pub const ARENA_WIN_RATING_MODIFIER_2_LIKE_CPP: f32 = 24.0;
/// C++ `CONFIG_ARENA_LOSE_RATING_MODIFIER` default (`World.cpp:1358`).
pub const ARENA_LOSE_RATING_MODIFIER_LIKE_CPP: f32 = 24.0;
/// C++ `CONFIG_ARENA_MATCHMAKER_RATING_MODIFIER` default (`World.cpp:1359`).
pub const ARENA_MMR_MODIFIER_LIKE_CPP: f32 = 24.0;
/// C++ `ARENA_TIMELIMIT_POINTS_LOSS` (`Battleground.h:212`, `Arena.cpp:208-215`).
pub const ARENA_TIMELIMIT_POINTS_LOSS_LIKE_CPP: i32 = -16;

/// C++ `ArenaTeamTypes` (`ArenaTeam.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ArenaTeamBracketLikeCpp {
    TwoVsTwo = 2,
    ThreeVsThree = 3,
    FiveVsFive = 5,
}

impl ArenaTeamBracketLikeCpp {
    /// C++ `ArenaTeam::GetSlotByType` (`0 = 2v2`, `1 = 3v3`, `2 = 5v5`).
    #[must_use]
    pub const fn slot(self) -> u8 {
        match self {
            Self::TwoVsTwo => 0,
            Self::ThreeVsThree => 1,
            Self::FiveVsFive => 2,
        }
    }
}

/// C++ `ArenaTeamMember` (`ArenaTeam.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaTeamMemberLikeCpp {
    pub guid: ObjectGuid,
    pub personal_rating: u16,
    pub matchmaker_rating: u16,
    pub week_games: u16,
    pub week_wins: u16,
    pub season_games: u16,
    pub season_wins: u16,
}

impl ArenaTeamMemberLikeCpp {
    #[must_use]
    pub const fn new_like_cpp(guid: ObjectGuid) -> Self {
        Self {
            guid,
            personal_rating: ARENA_START_RATING_LIKE_CPP,
            matchmaker_rating: ARENA_START_MMR_LIKE_CPP,
            week_games: 0,
            week_wins: 0,
            season_games: 0,
            season_wins: 0,
        }
    }

    pub fn modify_personal_rating_like_cpp(&mut self, mod_val: i32) {
        let next = i32::from(self.personal_rating).saturating_add(mod_val);
        self.personal_rating = next.clamp(0, i32::from(u16::MAX)) as u16;
    }

    pub fn modify_matchmaker_rating_like_cpp(&mut self, mod_val: i32) {
        let next = i32::from(self.matchmaker_rating).saturating_add(mod_val);
        self.matchmaker_rating = next.clamp(0, i32::from(u16::MAX)) as u16;
    }
}

/// C++ `ArenaTeamStats` + roster (`ArenaTeam.h`, `ArenaTeam.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaTeamRecordLikeCpp {
    pub team_id: u32,
    pub bracket: ArenaTeamBracketLikeCpp,
    pub rating: u16,
    pub week_games: u16,
    pub week_wins: u16,
    pub season_games: u16,
    pub season_wins: u16,
    pub rank: u32,
    pub members: Vec<ArenaTeamMemberLikeCpp>,
}

/// Result of resolving one arena match side (`WonAgainst` / `LostAgainst`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaMatchDeltaLikeCpp {
    pub rating_change: i32,
    pub mmr_change: i32,
    pub new_team_rating: u16,
}

/// C++ `ArenaTeam::GetChanceAgainst(uint32 ownRating, uint32 opponentRating)`
/// (`ArenaTeam.cpp:534-539`).
#[must_use]
pub fn arena_chance_against_like_cpp(own_rating: u32, opponent_rating: u32) -> f32 {
    1.0_f32
        / (1.0_f32
            + (10.0_f32.ln() * (opponent_rating as f32 - own_rating as f32) / 650.0_f32).exp())
}

/// C++ `ArenaTeam::GetMatchmakerRatingMod(uint32 ownRating, uint32 opponentRating, bool won)`
/// (`ArenaTeam.cpp:541-565`).
#[must_use]
pub fn arena_mmr_mod_like_cpp(own_mmr: u32, opponent_mmr: u32, won: bool) -> i32 {
    let chance = arena_chance_against_like_cpp(own_mmr, opponent_mmr);
    let won_mod = if won { 1.0_f32 } else { 0.0_f32 };
    let delta = (won_mod - chance) * ARENA_MMR_MODIFIER_LIKE_CPP;
    delta.ceil() as i32
}

/// C++ `ArenaTeam::GetRatingMod(uint32 ownRating, uint32 opponentRating, bool won)`
/// (`ArenaTeam.cpp:567-596`).
#[must_use]
pub fn arena_rating_mod_like_cpp(own_rating: u32, opponent_rating: u32, won: bool) -> i32 {
    let chance = arena_chance_against_like_cpp(own_rating, opponent_rating);
    let delta = if won {
        if own_rating < 1300 {
            let win_mod_1 = ARENA_WIN_RATING_MODIFIER_1_LIKE_CPP;
            if own_rating < 1000 {
                win_mod_1 * (1.0_f32 - chance)
            } else {
                ((win_mod_1 / 2.0_f32)
                    + ((win_mod_1 / 2.0_f32) * (1300.0_f32 - own_rating as f32) / 300.0_f32))
                    * (1.0_f32 - chance)
            }
        } else {
            ARENA_WIN_RATING_MODIFIER_2_LIKE_CPP * (1.0_f32 - chance)
        }
    } else {
        ARENA_LOSE_RATING_MODIFIER_LIKE_CPP * (-chance)
    };
    delta.ceil() as i32
}

impl ArenaTeamRecordLikeCpp {
    #[must_use]
    pub fn new_like_cpp(team_id: u32, bracket: ArenaTeamBracketLikeCpp) -> Self {
        Self {
            team_id,
            bracket,
            rating: ARENA_START_RATING_LIKE_CPP,
            week_games: 0,
            week_wins: 0,
            season_games: 0,
            season_wins: 0,
            rank: 0,
            members: Vec::new(),
        }
    }

    /// C++ `ArenaTeam::GetAverageMMR` (`ArenaTeam.cpp:505-532`) over active participant GUIDs.
    #[must_use]
    pub fn average_mmr_like_cpp(&self, active_members: &[ObjectGuid]) -> u32 {
        let mut total = 0u32;
        let mut count = 0u32;
        for member in &self.members {
            if active_members.contains(&member.guid) {
                total = total.saturating_add(u32::from(member.matchmaker_rating));
                count += 1;
            }
        }
        if count == 0 { 0 } else { total / count }
    }

    fn finish_game_like_cpp(&mut self, rating_change: i32) {
        let next = i32::from(self.rating).saturating_add(rating_change);
        self.rating = next.clamp(0, i32::from(u16::MAX)) as u16;
        self.week_games = self.week_games.saturating_add(1);
        self.season_games = self.season_games.saturating_add(1);
    }

    /// C++ `ArenaTeam::WonAgainst` (`ArenaTeam.cpp:623-641`).
    pub fn won_against_like_cpp(
        &mut self,
        own_mmr: u32,
        opponent_mmr: u32,
    ) -> ArenaMatchDeltaLikeCpp {
        let mmr_change = arena_mmr_mod_like_cpp(own_mmr, opponent_mmr, true);
        let rating_change = arena_rating_mod_like_cpp(u32::from(self.rating), opponent_mmr, true);
        self.finish_game_like_cpp(rating_change);
        self.week_wins = self.week_wins.saturating_add(1);
        self.season_wins = self.season_wins.saturating_add(1);
        ArenaMatchDeltaLikeCpp {
            rating_change,
            mmr_change,
            new_team_rating: self.rating,
        }
    }

    /// C++ `ArenaTeam::LostAgainst` (`ArenaTeam.cpp:643-658`).
    pub fn lost_against_like_cpp(
        &mut self,
        own_mmr: u32,
        opponent_mmr: u32,
    ) -> ArenaMatchDeltaLikeCpp {
        let mmr_change = arena_mmr_mod_like_cpp(own_mmr, opponent_mmr, false);
        let rating_change = arena_rating_mod_like_cpp(u32::from(self.rating), opponent_mmr, false);
        self.finish_game_like_cpp(rating_change);
        ArenaMatchDeltaLikeCpp {
            rating_change,
            mmr_change,
            new_team_rating: self.rating,
        }
    }

    /// C++ `Arena::EndBattleground(TEAM_OTHER)` timeout draw (`Arena.cpp:208-215`):
    /// deducts `ARENA_TIMELIMIT_POINTS_LOSS` (`-16`) via `FinishGame(-16)` with `mmr_change = 0`.
    pub fn finish_draw_timelimit_like_cpp(&mut self) -> ArenaMatchDeltaLikeCpp {
        self.finish_game_like_cpp(ARENA_TIMELIMIT_POINTS_LOSS_LIKE_CPP);
        ArenaMatchDeltaLikeCpp {
            rating_change: ARENA_TIMELIMIT_POINTS_LOSS_LIKE_CPP,
            mmr_change: 0,
            new_team_rating: self.rating,
        }
    }

    /// C++ `ArenaTeam::MemberWon` (`ArenaTeam.cpp:708-731`).
    pub fn member_won_like_cpp(
        &mut self,
        member_guid: ObjectGuid,
        against_mmr: u32,
        mmr_change: i32,
    ) -> Option<i32> {
        let member = self.members.iter_mut().find(|m| m.guid == member_guid)?;
        let personal_mod =
            arena_rating_mod_like_cpp(u32::from(member.personal_rating), against_mmr, true);
        member.modify_personal_rating_like_cpp(personal_mod);
        member.modify_matchmaker_rating_like_cpp(mmr_change);
        member.week_games = member.week_games.saturating_add(1);
        member.week_wins = member.week_wins.saturating_add(1);
        member.season_games = member.season_games.saturating_add(1);
        member.season_wins = member.season_wins.saturating_add(1);
        Some(personal_mod)
    }

    /// C++ `ArenaTeam::MemberLost` / `OfflineMemberLost` (`ArenaTeam.cpp:660-706`).
    pub fn member_lost_like_cpp(
        &mut self,
        member_guid: ObjectGuid,
        against_mmr: u32,
        mmr_change: i32,
    ) -> Option<i32> {
        let member = self.members.iter_mut().find(|m| m.guid == member_guid)?;
        let personal_mod =
            arena_rating_mod_like_cpp(u32::from(member.personal_rating), against_mmr, false);
        member.modify_personal_rating_like_cpp(personal_mod);
        member.modify_matchmaker_rating_like_cpp(mmr_change);
        member.week_games = member.week_games.saturating_add(1);
        member.season_games = member.season_games.saturating_add(1);
        Some(personal_mod)
    }

    /// C++ `ArenaTeam::FinishWeek` (`ArenaTeam.cpp:778-797`).
    pub fn finish_week_like_cpp(&mut self) -> bool {
        if self.week_games == 0 {
            return false;
        }
        self.week_games = 0;
        self.week_wins = 0;
        for member in &mut self.members {
            member.week_games = 0;
            member.week_wins = 0;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_elo_chance_mmr_and_rating_modifiers_match_cpp() {
        // Equal ratings -> exact 0.5 win probability.
        let equal = arena_chance_against_like_cpp(1500, 1500);
        assert!((equal - 0.5).abs() < 1e-5);
        assert_eq!(arena_mmr_mod_like_cpp(1500, 1500, true), 12);
        assert_eq!(arena_mmr_mod_like_cpp(1500, 1500, false), -12);

        // Fresh 0-rating team beating 1500 MMR opponent gets near full 48 rating modifier.
        let fresh_win = arena_rating_mod_like_cpp(0, 1500, true);
        assert!((47..=48).contains(&fresh_win));

        // 1500 team beating 1500 opponent gets +12; losing drops -12.
        assert_eq!(arena_rating_mod_like_cpp(1500, 1500, true), 12);
        assert_eq!(arena_rating_mod_like_cpp(1500, 1500, false), -12);

        // Mid-band (1150) linearly interpolates win modifier between 48 and 24 -> 36 * (1 - chance).
        let mid_win = arena_rating_mod_like_cpp(1150, 1150, true);
        assert_eq!(mid_win, 18);
    }

    #[test]
    fn arena_team_won_lost_member_stats_and_weekly_reset_match_cpp() {
        let p1 = ObjectGuid::create_player(1, 101);
        let p2 = ObjectGuid::create_player(1, 102);
        let mut team = ArenaTeamRecordLikeCpp::new_like_cpp(7, ArenaTeamBracketLikeCpp::TwoVsTwo);
        team.rating = 1500;
        let mut m1 = ArenaTeamMemberLikeCpp::new_like_cpp(p1);
        m1.personal_rating = 1500;
        m1.matchmaker_rating = 1600;
        let mut m2 = ArenaTeamMemberLikeCpp::new_like_cpp(p2);
        m2.personal_rating = 1500;
        m2.matchmaker_rating = 1400;
        team.members.push(m1);
        team.members.push(m2);

        let avg = team.average_mmr_like_cpp(&[p1, p2]);
        assert_eq!(avg, 1500);

        let win = team.won_against_like_cpp(avg, 1500);
        assert_eq!(win.rating_change, 12);
        assert_eq!(win.mmr_change, 12);
        assert_eq!(team.rating, 1512);
        assert_eq!(team.week_wins, 1);
        assert_eq!(team.season_games, 1);

        assert_eq!(team.member_won_like_cpp(p1, 1500, win.mmr_change), Some(12));
        assert_eq!(team.members[0].personal_rating, 1512);
        assert_eq!(team.members[0].matchmaker_rating, 1612);
        assert_eq!(team.members[0].week_wins, 1);

        // Loss updates games without incrementing wins and clamps at 0 if needed.
        let loss = team.lost_against_like_cpp(1512, 1500);
        assert!(loss.rating_change < 0);
        assert_eq!(team.week_games, 2);
        assert_eq!(team.week_wins, 1);
        assert!(
            team.member_lost_like_cpp(p2, 1500, loss.mmr_change)
                .is_some()
        );

        // Weekly reset clears week_* while preserving season_* and ratings.
        assert!(team.finish_week_like_cpp());
        assert_eq!(team.week_games, 0);
        assert_eq!(team.season_games, 2);
        assert_eq!(team.members[0].week_games, 0);
        assert_eq!(team.members[0].season_wins, 1);
        assert!(!team.finish_week_like_cpp());
    }
}
