// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `CreatureGroup` formation accessors, aggro propagation (`MemberEngagingTarget`),
//! leader movement gate (`CanLeaderStartMoving`), `FormationReset`, and lock-free
//! destructible building `sEventScripts` / BG gate queues (Wave P2.213 / `#48`).
//!
//! C++ 3.4.3 anchors (`/home/server/woltk-trinity-legacy`):
//! - `src/server/game/Entities/Creature/CreatureGroups.{h,cpp}`
//! - `src/server/game/Entities/GameObject/GameObject.cpp:3540-3681`

use std::sync::{Mutex, OnceLock};

use wow_core::ObjectGuid;
use wow_entities::CreatureAiState;

use crate::{GridLifecycle, Map, SpawnId, TerrainGridLoader};

/// C++ `UNIT_STATE_FOLLOW_FORMATION | UNIT_STATE_FOLLOW_FORMATION_MOVE` bitmask.
const UNIT_STATE_FOLLOW_FORMATION_MASK_LIKE_CPP: u32 = 0x0008_0000 | 0x2000_0000;

/// C++ `GroupAIFlags::FLAG_MEMBERS_ASSIST_LEADER` (`CreatureGroups.h:28`).
pub const FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP: u32 = 0x0000_0001;
/// C++ `GroupAIFlags::FLAG_LEADER_ASSISTS_MEMBER` (`CreatureGroups.h:29`).
pub const FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP: u32 = 0x0000_0002;
/// C++ `GroupAIFlags::FLAG_MEMBERS_ASSIST_MEMBER` (`CreatureGroups.h:30`).
pub const FORMATION_FLAG_MEMBERS_ASSIST_MEMBER_LIKE_CPP: u32 =
    FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP | FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP;
/// C++ `GroupAIFlags::FLAG_IDLE_IN_FORMATION` (`CreatureGroups.h:31`).
pub const FORMATION_FLAG_IDLE_IN_FORMATION_LIKE_CPP: u32 = 0x0000_0200;

/// One triggered `sEventScripts` / `GameEvents::Trigger` event emitted by a
/// destructible building (`DamageEvent`, `DamagedEvent`, `DestroyedEvent`, `RebuildingEvent`)
/// for outer dispatch in `boss_encounter_dispatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingGameObjectGameEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub event_id: u32,
    pub source_guid: Option<ObjectGuid>,
    pub target_guid: ObjectGuid,
}

/// One destroyed PvP destructible building/gate queued from siege vehicle or
/// player casts so outer battleground/Wintergrasp runtimes invoke `DestroyGate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingDestructibleGateDestroyedLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub go_guid: ObjectGuid,
    pub go_entry: u32,
    pub attacker_player_guid: ObjectGuid,
}

static PENDING_GO_GAME_EVENTS_LIKE_CPP: OnceLock<Mutex<Vec<PendingGameObjectGameEventLikeCpp>>> =
    OnceLock::new();
static PENDING_DESTRUCTIBLE_GATES_LIKE_CPP: OnceLock<
    Mutex<Vec<PendingDestructibleGateDestroyedLikeCpp>>,
> = OnceLock::new();

pub fn push_pending_game_object_game_events_like_cpp(
    events: impl IntoIterator<Item = PendingGameObjectGameEventLikeCpp>,
) {
    let lock = PENDING_GO_GAME_EVENTS_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = lock.lock() {
        guard.extend(events);
    }
}

#[must_use]
pub fn take_pending_game_object_game_events_like_cpp() -> Vec<PendingGameObjectGameEventLikeCpp> {
    let lock = PENDING_GO_GAME_EVENTS_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()));
    lock.lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

pub fn clear_pending_game_object_game_events_for_tests_like_cpp() {
    let lock = PENDING_GO_GAME_EVENTS_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = lock.lock() {
        guard.clear();
    }
}

pub fn push_pending_destructible_gate_destroyed_like_cpp(
    event: PendingDestructibleGateDestroyedLikeCpp,
) {
    let lock = PENDING_DESTRUCTIBLE_GATES_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = lock.lock() {
        guard.push(event);
    }
}

#[must_use]
pub fn take_pending_destructible_gates_destroyed_like_cpp()
-> Vec<PendingDestructibleGateDestroyedLikeCpp> {
    let lock = PENDING_DESTRUCTIBLE_GATES_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()));
    lock.lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

pub fn clear_pending_destructible_gates_for_tests_like_cpp() {
    let lock = PENDING_DESTRUCTIBLE_GATES_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = lock.lock() {
        guard.clear();
    }
}

impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    /// Sorted list of all active formation `leader_spawn_id`s registered on this map.
    #[must_use]
    pub fn creature_group_leader_spawn_ids_like_cpp(&self) -> Vec<SpawnId> {
        let mut ids: Vec<SpawnId> = self
            .creature_group_holder_like_cpp
            .keys()
            .copied()
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Deterministic sorted list of live member GUIDs currently in `leader_spawn_id`'s formation.
    #[must_use]
    pub fn creature_group_members_like_cpp(&self, leader_spawn_id: SpawnId) -> Vec<ObjectGuid> {
        let mut members: Vec<ObjectGuid> = self
            .creature_group_holder_like_cpp
            .get(&leader_spawn_id)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        members.sort();
        members
    }

    /// Resolve the live leader `ObjectGuid` for `leader_spawn_id` (matching `CreatureGroup::_leader`).
    #[must_use]
    pub fn creature_group_leader_guid_like_cpp(
        &self,
        leader_spawn_id: SpawnId,
    ) -> Option<ObjectGuid> {
        let members = self.creature_group_members_like_cpp(leader_spawn_id);
        let mut fallback = None;
        for guid in members {
            let Some(creature) = self.get_typed_creature(guid) else {
                continue;
            };
            if creature.spawn_id() == leader_spawn_id {
                if creature.is_alive() {
                    return Some(guid);
                }
                fallback.get_or_insert(guid);
            }
        }
        fallback
    }

    /// Register an already-spawned canonical creature carrying `formation_info_like_cpp`
    /// into `Map::creature_group_holder_like_cpp` (`FormationMgr::AddCreatureToGroup`).
    pub fn register_creature_in_formation_group_like_cpp(
        &mut self,
        creature_guid: ObjectGuid,
    ) -> bool {
        let Some(leader_spawn_id) = self
            .get_typed_creature(creature_guid)
            .and_then(|c| c.formation_info_like_cpp().map(|info| info.leader_spawn_id))
        else {
            return false;
        };
        if leader_spawn_id == 0 {
            return false;
        }
        self.creature_group_holder_like_cpp
            .entry(leader_spawn_id)
            .or_default()
            .insert(creature_guid);
        true
    }

    /// C++ `CreatureGroup::CanLeaderStartMoving()` (`CreatureGroups.cpp:295-307`):
    /// returns `false` if any alive non-leader member in the group is engaged or returning home.
    #[must_use]
    pub fn can_formation_leader_start_moving_like_cpp(&self, leader_spawn_id: SpawnId) -> bool {
        let leader_guid = self.creature_group_leader_guid_like_cpp(leader_spawn_id);
        for member_guid in self.creature_group_members_like_cpp(leader_spawn_id) {
            if Some(member_guid) == leader_guid {
                continue;
            }
            let Some(member) = self.get_typed_creature(member_guid) else {
                continue;
            };
            if !member.is_alive() {
                continue;
            }
            if member.is_in_combat()
                || member.ai_ownership().combat_target.is_some()
                || member.ai_state() == CreatureAiState::Returning
            {
                return false;
            }
        }
        true
    }

    /// C++ `CreatureGroup::MemberEngagingTarget(Creature* member, Unit* target)`
    /// (`CreatureGroups.cpp:226-260`).
    ///
    /// Non-recursively propagates combat engagement across formation members according to
    /// `FLAG_MEMBERS_ASSIST_LEADER (0x01)` and `FLAG_LEADER_ASSISTS_MEMBER (0x02)`.
    /// Returns the list of newly engaged companion creature GUIDs so callers can publish
    /// `SMSG_AI_REACTION` / attack-start notifications strictly outside `MapManager` locks.
    pub fn propagate_formation_aggro_like_cpp(
        &mut self,
        member_guid: ObjectGuid,
        target_guid: ObjectGuid,
    ) -> Vec<ObjectGuid> {
        if target_guid.is_empty() {
            return Vec::new();
        }
        let Some((leader_spawn_id, group_ai)) =
            self.get_typed_creature(member_guid).and_then(|c| {
                c.formation_info_like_cpp()
                    .map(|i| (i.leader_spawn_id, i.group_ai))
            })
        else {
            return Vec::new();
        };
        if leader_spawn_id == 0 || group_ai == 0 {
            return Vec::new();
        }

        // Ensure dynamic test/runtime spawns carrying `formation_info` are indexed.
        self.creature_group_holder_like_cpp
            .entry(leader_spawn_id)
            .or_default()
            .insert(member_guid);

        let leader_guid = self.creature_group_leader_guid_like_cpp(leader_spawn_id);
        let member_is_leader = Some(member_guid) == leader_guid
            || self
                .get_typed_creature(member_guid)
                .is_some_and(|c| c.spawn_id() == leader_spawn_id);

        if member_is_leader {
            if group_ai & FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP == 0 {
                return Vec::new();
            }
        } else if group_ai & FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP == 0 {
            return Vec::new();
        }

        let members = self.creature_group_members_like_cpp(leader_spawn_id);
        let mut newly_engaged = Vec::new();
        for other_guid in members {
            if other_guid == member_guid {
                continue;
            }
            let other_is_leader = Some(other_guid) == leader_guid
                || self
                    .get_typed_creature(other_guid)
                    .is_some_and(|c| c.spawn_id() == leader_spawn_id);
            let should_assist = if other_is_leader {
                group_ai & FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP != 0
            } else {
                group_ai & FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP != 0
            };
            if !should_assist {
                continue;
            }

            let Some(other) = self.get_typed_creature_mut(other_guid) else {
                continue;
            };
            if !other.is_alive() {
                continue;
            }
            if other.is_in_combat() || other.ai_ownership().combat_target.is_some() {
                continue;
            }
            other
                .unit_mut()
                .subsystems_mut()
                .combat
                .add_threat(target_guid, 1.0);
            other.unit_mut().set_attacking(Some(target_guid));
            other.ai_ownership_mut().combat_target = Some(target_guid);
            other.set_ai_state(CreatureAiState::InCombat);
            other.set_active_formation_generator_like_cpp(None);
            other
                .unit_mut()
                .clear_unit_state(UNIT_STATE_FOLLOW_FORMATION_MASK_LIKE_CPP);
            newly_engaged.push(other_guid);
        }
        newly_engaged
    }

    /// C++ `CreatureGroup::FormationReset(bool dismiss)` (`CreatureGroups.cpp:262-274`):
    /// stops formation follow movement on alive non-leader members (`MoveIdle`) when the
    /// leader evades or dies.
    pub fn reset_formation_like_cpp(&mut self, leader_spawn_id: SpawnId) -> Vec<ObjectGuid> {
        let leader_guid = self.creature_group_leader_guid_like_cpp(leader_spawn_id);
        let members = self.creature_group_members_like_cpp(leader_spawn_id);
        let mut reset_members = Vec::new();
        for member_guid in members {
            if Some(member_guid) == leader_guid {
                continue;
            }
            let Some(member) = self.get_typed_creature_mut(member_guid) else {
                continue;
            };
            if !member.is_alive() {
                continue;
            }
            let had_formation = member.active_formation_generator_like_cpp().is_some()
                || member
                    .unit()
                    .has_unit_state(UNIT_STATE_FOLLOW_FORMATION_MASK_LIKE_CPP);
            member.set_active_formation_generator_like_cpp(None);
            member
                .unit_mut()
                .clear_unit_state(UNIT_STATE_FOLLOW_FORMATION_MASK_LIKE_CPP);
            if let Some(spline) = member.runtime_like_cpp_mut().active_move_spline.as_mut() {
                spline.finalize();
            }
            if !member.is_in_combat() && member.ai_state() != CreatureAiState::Returning {
                member.set_ai_state(CreatureAiState::Idle);
            }
            if had_formation {
                reset_members.push(member_guid);
            }
        }
        reset_members
    }
}
