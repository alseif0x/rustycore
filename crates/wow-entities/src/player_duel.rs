// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical player duel state, runtime metadata, and `PlayerDataValues` field
//! transitions (`Player.h::DuelInfo`, `SharedDefines.h::DuelCompleteType`).

use wow_core::ObjectGuid;

use crate::Player;

pub const PLAYER_DATA_DUEL_ARBITER_BIT: usize = 4;
pub const PLAYER_DATA_DUEL_TEAM_BIT: usize = 19;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerDuelStateLikeCpp {
    Challenged,
    Countdown,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerDuelInfoLikeCpp {
    pub opponent: ObjectGuid,
    pub state: PlayerDuelStateLikeCpp,
}

/// C++ `DuelCompleteType` (`SharedDefines.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerDuelCompleteTypeLikeCpp {
    Interrupted = 0,
    Won = 1,
    Fled = 2,
}

/// Canonical runtime metadata for an active duel (`Player.h::DuelInfo`), stored
/// alongside [`PlayerDuelInfoLikeCpp`] without altering its compact test-visible layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerDuelRuntimeLikeCpp {
    pub initiator: ObjectGuid,
    pub start_time_secs: u64,
    pub start_instant: Option<std::time::Instant>,
    pub out_of_bounds_time_secs: Option<u64>,
    pub is_mounted: bool,
    pub to_the_death: bool,
    pub pending_melee_knockout: bool,
}

impl Player {
    pub const fn duel_info_like_cpp(&self) -> Option<PlayerDuelInfoLikeCpp> {
        self.duel
    }

    pub fn set_duel_info_like_cpp(&mut self, duel: Option<PlayerDuelInfoLikeCpp>) {
        self.duel = duel;
        if duel.is_none() {
            self.duel_runtime = None;
        }
    }

    pub const fn duel_runtime_like_cpp(&self) -> Option<PlayerDuelRuntimeLikeCpp> {
        self.duel_runtime
    }

    pub fn set_duel_runtime_like_cpp(&mut self, runtime: Option<PlayerDuelRuntimeLikeCpp>) {
        self.duel_runtime = runtime;
    }

    pub const fn duel_arbiter_like_cpp(&self) -> Option<ObjectGuid> {
        self.duel_arbiter
    }

    pub fn set_duel_arbiter_like_cpp(&mut self, arbiter: Option<ObjectGuid>) {
        self.duel_arbiter = arbiter;
        self.set_player_guid(
            PLAYER_DATA_DUEL_ARBITER_BIT,
            arbiter.unwrap_or(ObjectGuid::EMPTY),
            |data| &mut data.duel_arbiter,
        );
    }

    pub const fn duel_team_like_cpp(&self) -> u32 {
        self.data.duel_team
    }

    pub fn set_duel_team_like_cpp(&mut self, team: u32) {
        self.set_player_u32(PLAYER_DATA_DUEL_TEAM_BIT, team, |data| &mut data.duel_team);
    }

    pub fn set_duel_opponent_in_progress_like_cpp(&mut self, opponent: ObjectGuid) {
        self.duel = Some(PlayerDuelInfoLikeCpp {
            opponent,
            state: PlayerDuelStateLikeCpp::InProgress,
        });
    }

    pub fn clear_duel_like_cpp(&mut self) {
        self.duel = None;
        self.duel_runtime = None;
        self.set_duel_arbiter_like_cpp(None);
        self.set_duel_team_like_cpp(0);
    }

    pub fn is_dueling_opponent_in_progress_like_cpp(&self, opponent: ObjectGuid) -> bool {
        self.duel.is_some_and(|duel| {
            duel.opponent == opponent && duel.state == PlayerDuelStateLikeCpp::InProgress
        })
    }
}
