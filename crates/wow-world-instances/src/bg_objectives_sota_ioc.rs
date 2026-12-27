// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.32 WotLK 3.4.3 Strand of the Ancients (`BattlegroundSA.h/.cpp`)
//! and Isle of Conquest (`BattlegroundIC.h/.cpp`) Battleground objective engines
//! (L16 / #48).

use wow_core::ObjectGuid;

use crate::bg_match_tracker::{
    BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP, BG_LOSER_BONUS_HONOR_LIKE_CPP,
    BG_WINNER_BONUS_HONOR_LIKE_CPP, BgMatchStateLikeCpp, BgTeamLikeCpp,
    PVP_STAT_IC_BASES_ASSAULTED_LIKE_CPP, PVP_STAT_IC_BASES_DEFENDED_LIKE_CPP,
    PVP_STAT_SA_DEMOLISHERS_DESTROYED_LIKE_CPP, PVP_STAT_SA_GATES_DESTROYED_LIKE_CPP,
};

// ============================================================================
// Strand of the Ancients (BattlegroundSA.h / BattlegroundSA.cpp)
// ============================================================================

/// C++ `BG_SA_WARMUPLENGTH` (`BattlegroundSA.h:109`, 120 seconds).
pub const BG_SA_WARMUP_LENGTH_MS_LIKE_CPP: u32 = 120_000;
/// C++ `BG_SA_ROUNDLENGTH` (`BattlegroundSA.h:110`, 10 minutes).
pub const BG_SA_ROUND_LENGTH_MS_LIKE_CPP: u32 = 600_000;
/// C++ `MAX_GATES` (`BattlegroundSA.h`).
pub const BG_SA_GATE_COUNT_LIKE_CPP: usize = 6;

/// C++ Strand of the Ancients gate indices (`BattlegroundSA.h:517-522`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum SotaGateLikeCpp {
    Green = 0,
    Yellow = 1,
    Blue = 2,
    Red = 3,
    Purple = 4,
    Ancient = 5,
}

/// C++ `BG_SA_GateState` (`BattlegroundSA.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SotaGateStateLikeCpp {
    Intact = 1,
    Damaged = 2,
    Destroyed = 3,
}

/// C++ capturable Strand of the Ancients graveyard flags (`BattlegroundSA.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum SotaGraveyardLikeCpp {
    LeftWest = 0,
    RightEast = 1,
    Central = 2,
}

/// C++ `BG_SA_Status` (`BattlegroundSA.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SotaPhaseLikeCpp {
    WarmupRound1,
    Round1,
    SecondWarmup,
    Round2,
    Ended,
}

/// C++ `BG_SA_RoundScore` (`BattlegroundSA.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SotaRoundScoreLikeCpp {
    pub winner: BgTeamLikeCpp,
    pub time_ms: u32,
}

/// Canonical Strand of the Ancients objective state (`BattlegroundSA`, `BattlegroundSA.h/.cpp`).
#[derive(Debug, Clone)]
pub struct SotaObjectivesStateLikeCpp {
    pub phase: SotaPhaseLikeCpp,
    pub attackers: BgTeamLikeCpp,
    pub warmup_remaining_ms: u32,
    pub round_elapsed_ms: u32,
    pub round_limit_ms: u32,
    pub gates: [SotaGateStateLikeCpp; BG_SA_GATE_COUNT_LIKE_CPP],
    pub graveyards: [BgTeamLikeCpp; 3],
    pub round_scores: [Option<SotaRoundScoreLikeCpp>; 2],
    pub match_winner: Option<BgTeamLikeCpp>,
}

impl SotaObjectivesStateLikeCpp {
    #[must_use]
    pub fn new(initial_attackers: BgTeamLikeCpp) -> Self {
        let defenders = other_team(initial_attackers);
        Self {
            phase: SotaPhaseLikeCpp::WarmupRound1,
            attackers: initial_attackers,
            warmup_remaining_ms: BG_SA_WARMUP_LENGTH_MS_LIKE_CPP,
            round_elapsed_ms: 0,
            round_limit_ms: BG_SA_ROUND_LENGTH_MS_LIKE_CPP,
            gates: [SotaGateStateLikeCpp::Intact; BG_SA_GATE_COUNT_LIKE_CPP],
            graveyards: [defenders; 3],
            round_scores: [None, None],
            match_winner: None,
        }
    }

    #[must_use]
    pub fn defenders(&self) -> BgTeamLikeCpp {
        other_team(self.attackers)
    }

    #[must_use]
    pub fn is_gate_destroyed(&self, gate: SotaGateLikeCpp) -> bool {
        self.gates[gate as usize] == SotaGateStateLikeCpp::Destroyed
    }

    /// C++ `BattlegroundSA::EventPlayerUsedGO` gate preconditions (`BattlegroundSA.cpp:693-703`).
    #[must_use]
    pub fn can_activate_titan_relic_like_cpp(&self) -> bool {
        if !matches!(
            self.phase,
            SotaPhaseLikeCpp::Round1 | SotaPhaseLikeCpp::Round2
        ) {
            return false;
        }
        if !self.is_gate_destroyed(SotaGateLikeCpp::Ancient)
            || !self.is_gate_destroyed(SotaGateLikeCpp::Yellow)
        {
            return false;
        }
        if !self.is_gate_destroyed(SotaGateLikeCpp::Red)
            && !self.is_gate_destroyed(SotaGateLikeCpp::Purple)
        {
            return false;
        }
        self.is_gate_destroyed(SotaGateLikeCpp::Green)
            || self.is_gate_destroyed(SotaGateLikeCpp::Blue)
    }

    /// Record gate damage (`BattlegroundSA::EventPlayerDamagedGO`).
    pub fn damage_gate_like_cpp(&mut self, gate: SotaGateLikeCpp) -> bool {
        if !matches!(
            self.phase,
            SotaPhaseLikeCpp::Round1 | SotaPhaseLikeCpp::Round2
        ) {
            return false;
        }
        let slot = &mut self.gates[gate as usize];
        if *slot == SotaGateStateLikeCpp::Intact {
            *slot = SotaGateStateLikeCpp::Damaged;
            return true;
        }
        false
    }

    /// Record gate destruction (`BattlegroundSA::DestroyGate`) and credit player stat `231`.
    pub fn destroy_gate_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        gate: SotaGateLikeCpp,
        destroyer: ObjectGuid,
    ) -> bool {
        if !matches!(
            self.phase,
            SotaPhaseLikeCpp::Round1 | SotaPhaseLikeCpp::Round2
        ) {
            return false;
        }
        let slot = &mut self.gates[gate as usize];
        if *slot == SotaGateStateLikeCpp::Destroyed {
            return false;
        }
        *slot = SotaGateStateLikeCpp::Destroyed;
        match_state.record_objective_and_score(
            destroyer,
            self.attackers,
            PVP_STAT_SA_GATES_DESTROYED_LIKE_CPP,
            1,
            0,
            0,
        );
        true
    }

    /// Credit player stat `232` when destroying an enemy Demolisher (`BattlegroundSA::HandleKillUnit`).
    pub fn record_demolisher_destroyed_like_cpp(
        &self,
        match_state: &mut BgMatchStateLikeCpp,
        killer: ObjectGuid,
    ) {
        match_state.record_objective_and_score(
            killer,
            self.defenders(),
            PVP_STAT_SA_DEMOLISHERS_DESTROYED_LIKE_CPP,
            1,
            0,
            0,
        );
    }

    /// Capture one of the 3 capturable graveyards (`BattlegroundSA::CaptureGraveyard`).
    /// Only the current attacking team can capture defender graveyards.
    pub fn capture_graveyard_like_cpp(
        &mut self,
        gy: SotaGraveyardLikeCpp,
        actor_team: BgTeamLikeCpp,
    ) -> bool {
        if !matches!(
            self.phase,
            SotaPhaseLikeCpp::Round1 | SotaPhaseLikeCpp::Round2
        ) {
            return false;
        }
        if actor_team != self.attackers || self.graveyards[gy as usize] == self.attackers {
            return false;
        }
        self.graveyards[gy as usize] = self.attackers;
        true
    }

    /// Attacker activates the Titan Relic (`BattlegroundSA::EventPlayerUsedGO`, lines 858-910).
    /// Returns `Some(winner)` if Round 2 just concluded the match (`None` means draw or round 1 swap).
    pub fn activate_titan_relic_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        actor_team: BgTeamLikeCpp,
        now_secs: i64,
    ) -> Result<Option<BgTeamLikeCpp>, &'static str> {
        if actor_team != self.attackers {
            return Err("only attackers may activate the Titan Relic");
        }
        if !self.can_activate_titan_relic_like_cpp() {
            return Err("required outer/inner/ancient gates not yet destroyed");
        }
        match self.phase {
            SotaPhaseLikeCpp::Round1 => {
                self.round_scores[0] = Some(SotaRoundScoreLikeCpp {
                    winner: self.attackers,
                    time_ms: self.round_elapsed_ms.min(BG_SA_ROUND_LENGTH_MS_LIKE_CPP),
                });
                self.transition_to_round2_warmup_like_cpp();
                Ok(None)
            }
            SotaPhaseLikeCpp::Round2 => {
                self.round_scores[1] = Some(SotaRoundScoreLikeCpp {
                    winner: self.attackers,
                    time_ms: self.round_elapsed_ms.min(BG_SA_ROUND_LENGTH_MS_LIKE_CPP),
                });
                let winner = self.finish_match_like_cpp(match_state, now_secs);
                Ok(winner)
            }
            _ => Err("round not active"),
        }
    }

    /// Advance SotA timers (`BattlegroundSA::PostUpdateImpl`).
    /// Returns `Some(winner_opt)` when the battleground concludes (`None` inside `Some` = draw).
    pub fn tick_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        diff_ms: u32,
        now_secs: i64,
    ) -> Option<Option<BgTeamLikeCpp>> {
        match self.phase {
            SotaPhaseLikeCpp::WarmupRound1 => {
                if diff_ms >= self.warmup_remaining_ms {
                    self.warmup_remaining_ms = 0;
                    self.phase = SotaPhaseLikeCpp::Round1;
                    self.round_elapsed_ms = 0;
                    self.round_limit_ms = BG_SA_ROUND_LENGTH_MS_LIKE_CPP;
                } else {
                    self.warmup_remaining_ms -= diff_ms;
                }
                None
            }
            SotaPhaseLikeCpp::SecondWarmup => {
                if diff_ms >= self.warmup_remaining_ms {
                    self.warmup_remaining_ms = 0;
                    self.phase = SotaPhaseLikeCpp::Round2;
                    self.round_elapsed_ms = 0;
                    // C++ BattlegroundSA.cpp:353-354: Round 2 limit caps at Round 1 capture time.
                    self.round_limit_ms = self.round_scores[0]
                        .map(|r| r.time_ms.min(BG_SA_ROUND_LENGTH_MS_LIKE_CPP))
                        .unwrap_or(BG_SA_ROUND_LENGTH_MS_LIKE_CPP);
                } else {
                    self.warmup_remaining_ms -= diff_ms;
                }
                None
            }
            SotaPhaseLikeCpp::Round1 => {
                self.round_elapsed_ms = self.round_elapsed_ms.saturating_add(diff_ms);
                if self.round_elapsed_ms >= self.round_limit_ms {
                    self.round_scores[0] = Some(SotaRoundScoreLikeCpp {
                        winner: self.attackers,
                        time_ms: BG_SA_ROUND_LENGTH_MS_LIKE_CPP,
                    });
                    self.transition_to_round2_warmup_like_cpp();
                }
                None
            }
            SotaPhaseLikeCpp::Round2 => {
                self.round_elapsed_ms = self.round_elapsed_ms.saturating_add(diff_ms);
                if self.round_elapsed_ms >= self.round_limit_ms {
                    self.round_scores[1] = Some(SotaRoundScoreLikeCpp {
                        winner: self.defenders(),
                        time_ms: BG_SA_ROUND_LENGTH_MS_LIKE_CPP,
                    });
                    return Some(self.finish_match_like_cpp(match_state, now_secs));
                }
                None
            }
            SotaPhaseLikeCpp::Ended => None,
        }
    }

    fn transition_to_round2_warmup_like_cpp(&mut self) {
        self.attackers = other_team(self.attackers);
        let defenders = other_team(self.attackers);
        self.gates = [SotaGateStateLikeCpp::Intact; BG_SA_GATE_COUNT_LIKE_CPP];
        self.graveyards = [defenders; 3];
        self.phase = SotaPhaseLikeCpp::SecondWarmup;
        self.warmup_remaining_ms = BG_SA_WARMUP_LENGTH_MS_LIKE_CPP;
        self.round_elapsed_ms = 0;
    }

    /// C++ `BattlegroundSA.cpp:417-422` & `902-907`: lowest round time wins; tie => draw.
    fn finish_match_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        self.phase = SotaPhaseLikeCpp::Ended;
        let r0 = self.round_scores[0].unwrap_or(SotaRoundScoreLikeCpp {
            winner: self.defenders(),
            time_ms: BG_SA_ROUND_LENGTH_MS_LIKE_CPP,
        });
        let r1 = self.round_scores[1].unwrap_or(SotaRoundScoreLikeCpp {
            winner: self.attackers,
            time_ms: BG_SA_ROUND_LENGTH_MS_LIKE_CPP,
        });
        let winner = if r0.time_ms == r1.time_ms {
            None
        } else if r0.time_ms < r1.time_ms {
            Some(r0.winner)
        } else {
            Some(r1.winner)
        };
        self.match_winner = winner;
        if let Some(team) = winner {
            match_state.end_match(
                team,
                BG_WINNER_BONUS_HONOR_LIKE_CPP,
                BG_LOSER_BONUS_HONOR_LIKE_CPP,
                now_secs,
            );
        }
        winner
    }
}

// ============================================================================
// Isle of Conquest (BattlegroundIC.h / BattlegroundIC.cpp)
// ============================================================================

/// C++ `BANNER_STATE_CHANGE_TIME` (`BattlegroundIC.h:197`, 60 seconds).
pub const BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP: u32 = 60_000;
/// C++ `IC_RESOURCE_TIME` (`BattlegroundIC.h:195`, 45 seconds).
pub const BG_IC_RESOURCE_TICK_MS_LIKE_CPP: u32 = 45_000;
/// C++ `WORKSHOP_UPDATE_TIME` (`BattlegroundIC.h:193`, 3 minutes).
pub const BG_IC_WORKSHOP_UPDATE_MS_LIKE_CPP: u32 = 180_000;
/// C++ `DOCKS_UPDATE_TIME` (`BattlegroundIC.h:194`, 3 minutes).
pub const BG_IC_DOCKS_UPDATE_MS_LIKE_CPP: u32 = 180_000;
/// C++ `NPC_HIGH_COMMANDER_HALFORD_WYRMBANE` (`BattlegroundIC.h:33`, Alliance boss).
pub const BG_IC_NPC_HALFORD_WYRMBANE_LIKE_CPP: u32 = 34_924;
/// C++ `NPC_OVERLORD_AGMAR` (`BattlegroundIC.h:34`, Horde boss).
pub const BG_IC_NPC_OVERLORD_AGMAR_LIKE_CPP: u32 = 34_922;
/// C++ `MAX_NODE_TYPES` (`BattlegroundIC.h:834`).
pub const BG_IC_NODE_COUNT_LIKE_CPP: usize = 7;

/// C++ `ICNodePointType` (`BattlegroundIC.h:822-835`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum IocNodeLikeCpp {
    Refinery = 0,
    Quarry = 1,
    Docks = 2,
    Hangar = 3,
    Workshop = 4,
    GraveyardAlliance = 5,
    GraveyardHorde = 6,
}

impl IocNodeLikeCpp {
    pub const ALL: [Self; BG_IC_NODE_COUNT_LIKE_CPP] = [
        Self::Refinery,
        Self::Quarry,
        Self::Docks,
        Self::Hangar,
        Self::Workshop,
        Self::GraveyardAlliance,
        Self::GraveyardHorde,
    ];

    /// Refinery & Quarry grant +1 reinforcement per 45s tick (`BattlegroundIC.cpp:205-214`).
    #[must_use]
    pub const fn grants_reinforcements(self) -> bool {
        matches!(self, Self::Refinery | Self::Quarry)
    }
}

/// C++ `NodeState` (`BattlegroundIC.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IocNodeStateLikeCpp {
    Uncontrolled,
    ConflictAlliance,
    ConflictHorde,
    ControlledAlliance,
    ControlledHorde,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IocNodeInfoLikeCpp {
    pub state: IocNodeStateLikeCpp,
    pub timer_ms: u32,
    pub need_change: bool,
}

/// Canonical Isle of Conquest objective state (`BattlegroundIC`, `BattlegroundIC.h/.cpp`).
#[derive(Debug, Clone)]
pub struct IocObjectivesStateLikeCpp {
    pub reinforcements: [u32; 2],
    pub nodes: [IocNodeInfoLikeCpp; BG_IC_NODE_COUNT_LIKE_CPP],
    pub resource_timer_ms: u32,
    pub keep_gates_destroyed: [[bool; 3]; 2],
}

impl Default for IocObjectivesStateLikeCpp {
    fn default() -> Self {
        Self::new()
    }
}

impl IocObjectivesStateLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        let mut nodes = [IocNodeInfoLikeCpp {
            state: IocNodeStateLikeCpp::Uncontrolled,
            timer_ms: BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP,
            need_change: false,
        }; BG_IC_NODE_COUNT_LIKE_CPP];
        nodes[IocNodeLikeCpp::GraveyardAlliance as usize].state =
            IocNodeStateLikeCpp::ControlledAlliance;
        nodes[IocNodeLikeCpp::GraveyardHorde as usize].state = IocNodeStateLikeCpp::ControlledHorde;
        Self {
            reinforcements: [
                BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP,
                BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP,
            ],
            nodes,
            resource_timer_ms: BG_IC_RESOURCE_TICK_MS_LIKE_CPP,
            keep_gates_destroyed: [[false; 3]; 2],
        }
    }

    #[must_use]
    pub fn is_keep_breached(&self, defending_team: BgTeamLikeCpp) -> bool {
        self.keep_gates_destroyed[defending_team.index()]
            .iter()
            .any(|&destroyed| destroyed)
    }

    /// Click a node banner (`BattlegroundIC::EventPlayerClickedOnFlag`).
    /// Assaults neutral/enemy nodes into contested state (`60_000 ms`) or defends contested friendly nodes.
    pub fn click_node_banner_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        node: IocNodeLikeCpp,
        actor: ObjectGuid,
        team: BgTeamLikeCpp,
    ) -> bool {
        let info = &mut self.nodes[node as usize];
        match (info.state, team) {
            (
                IocNodeStateLikeCpp::Uncontrolled | IocNodeStateLikeCpp::ControlledHorde,
                BgTeamLikeCpp::Alliance,
            ) => {
                info.state = IocNodeStateLikeCpp::ConflictAlliance;
                info.timer_ms = BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP;
                info.need_change = true;
                match_state.record_objective_and_score(
                    actor,
                    team,
                    PVP_STAT_IC_BASES_ASSAULTED_LIKE_CPP,
                    1,
                    0,
                    0,
                );
                true
            }
            (
                IocNodeStateLikeCpp::Uncontrolled | IocNodeStateLikeCpp::ControlledAlliance,
                BgTeamLikeCpp::Horde,
            ) => {
                info.state = IocNodeStateLikeCpp::ConflictHorde;
                info.timer_ms = BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP;
                info.need_change = true;
                match_state.record_objective_and_score(
                    actor,
                    team,
                    PVP_STAT_IC_BASES_ASSAULTED_LIKE_CPP,
                    1,
                    0,
                    0,
                );
                true
            }
            (IocNodeStateLikeCpp::ConflictHorde, BgTeamLikeCpp::Alliance) => {
                info.state = IocNodeStateLikeCpp::ControlledAlliance;
                info.timer_ms = BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP;
                info.need_change = false;
                match_state.record_objective_and_score(
                    actor,
                    team,
                    PVP_STAT_IC_BASES_DEFENDED_LIKE_CPP,
                    1,
                    0,
                    0,
                );
                true
            }
            (IocNodeStateLikeCpp::ConflictAlliance, BgTeamLikeCpp::Horde) => {
                info.state = IocNodeStateLikeCpp::ControlledHorde;
                info.timer_ms = BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP;
                info.need_change = false;
                match_state.record_objective_and_score(
                    actor,
                    team,
                    PVP_STAT_IC_BASES_DEFENDED_LIKE_CPP,
                    1,
                    0,
                    0,
                );
                true
            }
            _ => false,
        }
    }

    /// Destroy one of the 3 Keep gates (`0..3`) for `defending_team`.
    pub fn destroy_keep_gate_like_cpp(
        &mut self,
        defending_team: BgTeamLikeCpp,
        gate_slot: usize,
    ) -> bool {
        if gate_slot >= 3 {
            return false;
        }
        let slot = &mut self.keep_gates_destroyed[defending_team.index()][gate_slot];
        if *slot {
            return false;
        }
        *slot = true;
        true
    }

    /// Record a player kill (`BattlegroundIC::HandleKillPlayer`, lines 397-404):
    /// victim team loses 1 reinforcement; reaching 0 immediately ends the match.
    pub fn on_player_killed_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        victim_team: BgTeamLikeCpp,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        let idx = victim_team.index();
        self.reinforcements[idx] = self.reinforcements[idx].saturating_sub(1);
        match_state.team_scores[idx] = self.reinforcements[idx];
        if self.reinforcements[idx] == 0 {
            let winner = other_team(victim_team);
            match_state.end_match(
                winner,
                BG_WINNER_BONUS_HONOR_LIKE_CPP,
                BG_LOSER_BONUS_HONOR_LIKE_CPP,
                now_secs,
            );
            return Some(winner);
        }
        None
    }

    /// Record a boss kill (`BattlegroundIC::HandleKillUnit`, lines 369-379).
    /// Requires the defending faction's Keep to be breached before the boss can fall.
    pub fn on_boss_killed_like_cpp(
        &mut self,
        match_state: &mut BgMatchStateLikeCpp,
        creature_entry: u32,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        let (defending_team, winner) = match creature_entry {
            BG_IC_NPC_HALFORD_WYRMBANE_LIKE_CPP => (BgTeamLikeCpp::Alliance, BgTeamLikeCpp::Horde),
            BG_IC_NPC_OVERLORD_AGMAR_LIKE_CPP => (BgTeamLikeCpp::Horde, BgTeamLikeCpp::Alliance),
            _ => return None,
        };
        if !self.is_keep_breached(defending_team) {
            return None;
        }
        match_state.end_match(
            winner,
            BG_WINNER_BONUS_HONOR_LIKE_CPP,
            BG_LOSER_BONUS_HONOR_LIKE_CPP,
            now_secs,
        );
        Some(winner)
    }

    /// Advance node capture timers (`60_000 ms`) and Refinery/Quarry resource ticks (`45_000 ms`)
    /// matching `BattlegroundIC::PostUpdateImpl` (lines 185-217).
    pub fn tick_like_cpp(&mut self, match_state: &mut BgMatchStateLikeCpp, diff_ms: u32) {
        for node in IocNodeLikeCpp::ALL {
            let info = &mut self.nodes[node as usize];
            if info.need_change {
                if diff_ms >= info.timer_ms {
                    info.state = match info.state {
                        IocNodeStateLikeCpp::ConflictAlliance => {
                            IocNodeStateLikeCpp::ControlledAlliance
                        }
                        IocNodeStateLikeCpp::ConflictHorde => IocNodeStateLikeCpp::ControlledHorde,
                        other => other,
                    };
                    info.need_change = false;
                    info.timer_ms = BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP;
                } else {
                    info.timer_ms -= diff_ms;
                }
            }
        }

        if diff_ms >= self.resource_timer_ms {
            for node in [IocNodeLikeCpp::Refinery, IocNodeLikeCpp::Quarry] {
                match self.nodes[node as usize].state {
                    IocNodeStateLikeCpp::ControlledAlliance => {
                        let idx = BgTeamLikeCpp::Alliance.index();
                        self.reinforcements[idx] = self.reinforcements[idx].saturating_add(1);
                        match_state.team_scores[idx] = self.reinforcements[idx];
                    }
                    IocNodeStateLikeCpp::ControlledHorde => {
                        let idx = BgTeamLikeCpp::Horde.index();
                        self.reinforcements[idx] = self.reinforcements[idx].saturating_add(1);
                        match_state.team_scores[idx] = self.reinforcements[idx];
                    }
                    _ => {}
                }
            }
            self.resource_timer_ms = BG_IC_RESOURCE_TICK_MS_LIKE_CPP;
        } else {
            self.resource_timer_ms -= diff_ms;
        }
    }
}

#[inline]
const fn other_team(team: BgTeamLikeCpp) -> BgTeamLikeCpp {
    match team {
        BgTeamLikeCpp::Alliance => BgTeamLikeCpp::Horde,
        BgTeamLikeCpp::Horde => BgTeamLikeCpp::Alliance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bg_match_tracker::{
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        BgMatchStatusLikeCpp,
    };

    #[test]
    fn sota_gate_preconditions_round_swap_and_fastest_time_win_match_cpp() {
        let mut match_state =
            BgMatchStateLikeCpp::new(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, 60701, 1_000);
        let ally = ObjectGuid::create_player(1, 1);
        let horde = ObjectGuid::create_player(1, 2);
        match_state.ensure_player(ally, Some(BgTeamLikeCpp::Alliance));
        match_state.ensure_player(horde, Some(BgTeamLikeCpp::Horde));

        let mut sa = SotaObjectivesStateLikeCpp::new(BgTeamLikeCpp::Alliance);
        assert_eq!(sa.phase, SotaPhaseLikeCpp::WarmupRound1);
        // Warmup -> Round 1 after 120s
        assert_eq!(
            sa.tick_like_cpp(&mut match_state, BG_SA_WARMUP_LENGTH_MS_LIKE_CPP, 1_120),
            None
        );
        assert_eq!(sa.phase, SotaPhaseLikeCpp::Round1);

        // Titan Relic blocked until outer + inner + yellow + ancient gates are destroyed.
        assert!(!sa.can_activate_titan_relic_like_cpp());
        assert!(sa.damage_gate_like_cpp(SotaGateLikeCpp::Green));
        assert!(sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Green, ally));
        assert!(sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Red, ally));
        assert!(sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Yellow, ally));
        assert!(!sa.can_activate_titan_relic_like_cpp());
        assert!(sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Ancient, ally));
        assert!(sa.can_activate_titan_relic_like_cpp());
        assert_eq!(
            match_state.players[&ally].bg_specific_stats[&PVP_STAT_SA_GATES_DESTROYED_LIKE_CPP],
            4
        );

        // Capture GY and activate Titan Relic at 240s into Round 1.
        assert!(
            sa.capture_graveyard_like_cpp(SotaGraveyardLikeCpp::Central, BgTeamLikeCpp::Alliance)
        );
        sa.tick_like_cpp(&mut match_state, 240_000, 1_360);
        assert_eq!(
            sa.activate_titan_relic_like_cpp(&mut match_state, BgTeamLikeCpp::Alliance, 1_360),
            Ok(None)
        );
        // Swapped to Horde attacking in SecondWarmup; gates reset to Intact.
        assert_eq!(sa.phase, SotaPhaseLikeCpp::SecondWarmup);
        assert_eq!(sa.attackers, BgTeamLikeCpp::Horde);
        assert!(!sa.is_gate_destroyed(SotaGateLikeCpp::Ancient));

        // Second warmup finishes -> Round 2 limit capped at Round 1's 240_000 ms!
        sa.tick_like_cpp(&mut match_state, BG_SA_WARMUP_LENGTH_MS_LIKE_CPP, 1_480);
        assert_eq!(sa.phase, SotaPhaseLikeCpp::Round2);
        assert_eq!(sa.round_limit_ms, 240_000);

        // Horde breaks through and clicks Titan Relic in 180_000 ms (< 240_000 ms) -> Horde wins!
        sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Blue, horde);
        sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Purple, horde);
        sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Yellow, horde);
        sa.destroy_gate_like_cpp(&mut match_state, SotaGateLikeCpp::Ancient, horde);
        sa.tick_like_cpp(&mut match_state, 180_000, 1_660);
        assert_eq!(
            sa.activate_titan_relic_like_cpp(&mut match_state, BgTeamLikeCpp::Horde, 1_660),
            Ok(Some(BgTeamLikeCpp::Horde))
        );
        assert_eq!(match_state.status, BgMatchStatusLikeCpp::WaitLeave);
        assert_eq!(match_state.winner, Some(BgTeamLikeCpp::Horde));
    }

    #[test]
    fn ioc_reinforcements_resource_ticks_keep_breach_and_boss_kill_match_cpp() {
        let mut match_state =
            BgMatchStateLikeCpp::new(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, 62801, 2_000);
        assert_eq!(match_state.team_scores, [400, 400]);
        let ally = ObjectGuid::create_player(1, 10);
        let horde = ObjectGuid::create_player(1, 20);
        match_state.ensure_player(ally, Some(BgTeamLikeCpp::Alliance));
        match_state.ensure_player(horde, Some(BgTeamLikeCpp::Horde));

        let mut ic = IocObjectivesStateLikeCpp::new();
        // Alliance assaults Quarry -> 60s capture -> +1 reinforcement every 45s.
        assert!(ic.click_node_banner_like_cpp(
            &mut match_state,
            IocNodeLikeCpp::Quarry,
            ally,
            BgTeamLikeCpp::Alliance
        ));
        assert_eq!(
            match_state.players[&ally].bg_specific_stats[&PVP_STAT_IC_BASES_ASSAULTED_LIKE_CPP],
            1
        );
        // Tick 45s (resource timer resets while Quarry is still contested) + 15s (Quarry captured at 60s).
        ic.tick_like_cpp(&mut match_state, BG_IC_RESOURCE_TICK_MS_LIKE_CPP);
        assert_eq!(ic.reinforcements[BgTeamLikeCpp::Alliance.index()], 400);
        ic.tick_like_cpp(
            &mut match_state,
            BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP - BG_IC_RESOURCE_TICK_MS_LIKE_CPP,
        );
        assert_eq!(
            ic.nodes[IocNodeLikeCpp::Quarry as usize].state,
            IocNodeStateLikeCpp::ControlledAlliance
        );
        // Next 30s completes the 45s resource cycle -> +1 reinforcement (401).
        ic.tick_like_cpp(&mut match_state, 30_000);
        assert_eq!(ic.reinforcements[BgTeamLikeCpp::Alliance.index()], 401);

        // Player kill subtracts 1 reinforcement from victim team.
        assert_eq!(
            ic.on_player_killed_like_cpp(&mut match_state, BgTeamLikeCpp::Horde, 2_120),
            None
        );
        assert_eq!(ic.reinforcements[BgTeamLikeCpp::Horde.index()], 399);

        // Boss kill ignored until Horde keep gate is breached.
        assert_eq!(
            ic.on_boss_killed_like_cpp(&mut match_state, BG_IC_NPC_OVERLORD_AGMAR_LIKE_CPP, 2_130),
            None
        );
        assert!(ic.destroy_keep_gate_like_cpp(BgTeamLikeCpp::Horde, 0));
        assert_eq!(
            ic.on_boss_killed_like_cpp(&mut match_state, BG_IC_NPC_OVERLORD_AGMAR_LIKE_CPP, 2_140),
            Some(BgTeamLikeCpp::Alliance)
        );
        assert_eq!(match_state.status, BgMatchStatusLikeCpp::WaitLeave);
        assert_eq!(match_state.winner, Some(BgTeamLikeCpp::Alliance));
    }
}
