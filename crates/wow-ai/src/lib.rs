// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature AI — state machine for NPC/mob behavior.
//!
//! Implements idle wandering, random movement, aggro detection, and
//! basic melee combat for server-controlled creatures.

use std::collections::VecDeque;
use std::time::Instant;

use rand::{Rng, SeedableRng, rngs::StdRng};
use wow_core::{ObjectGuid, Position, random_resize_vec_like_cpp};
use wow_instances::BossAiRef;

// ── CreatureAISelector ────────────────────────────────────────────

mod ai;
pub mod escort_and_follower;
pub mod smart_script;
#[cfg(test)]
#[path = "ai/tests/mod.rs"]
mod tests;
pub use ai::*;
pub use escort_and_follower::{
    DEFAULT_MAX_PLAYER_DISTANCE_LIKE_CPP, ESCORT_WAYPOINT_ARRIVAL_DIST_LIKE_CPP,
    EscortAiOutputLikeCpp, EscortAiStateLikeCpp, EscortWaypointLikeCpp,
    FOLLOWER_FOLLOW_HYSTERESIS_DIST_LIKE_CPP, FOLLOWER_UPDATE_INTERVAL_MS_LIKE_CPP,
    FollowerAiOutputLikeCpp, FollowerAiStateLikeCpp, STATE_ESCORT_ESCORTING_LIKE_CPP,
    STATE_ESCORT_NONE_LIKE_CPP, STATE_ESCORT_PAUSED_LIKE_CPP, STATE_ESCORT_RETURNING_LIKE_CPP,
    STATE_FOLLOW_COMPLETE_LIKE_CPP, STATE_FOLLOW_INPROGRESS_LIKE_CPP, STATE_FOLLOW_NONE_LIKE_CPP,
    STATE_FOLLOW_PAUSED_LIKE_CPP, STATE_FOLLOW_POSTEVENT_LIKE_CPP, STATE_FOLLOW_PREEVENT_LIKE_CPP,
};
pub use smart_script::{
    FlagMutationOp, SmartActionOutput, SmartActionType, SmartEventConditionEvaluatorLikeCpp,
    SmartEventConditionFilterLikeCpp, SmartEventContext, SmartEventType,
    SmartNearbyFriendlyUnitSnapshot, SmartNearbyObjectSnapshot, SmartReactState,
    SmartScriptHolder, SmartScriptRuntime, SmartScriptStore, SmartScriptType, SmartTargetSpec,
    SmartTargetType, smart_event_flags,
};

// ── CreatureAI::CanAIAttack ───────────────────────────────────────

// ── UnitAI::SelectTarget ──────────────────────────────────────────

// ── CreatureAI::EnterEvadeMode ────────────────────────────────────

// ── CreatureAI::TriggerAlert ──────────────────────────────────────

// ── CreatureAI::DoZoneInCombat ────────────────────────────────────

// ── ScriptedAI::SummonList ────────────────────────────────────────

// ── CreatureState ──────────────────────────────────────────────────

// ── CreatureAI ────────────────────────────────────────────────────

// ── Position distance helper ──────────────────────────────────────
// Position already has .distance() from wow-core; we define this
// convenience method here for internal use.
