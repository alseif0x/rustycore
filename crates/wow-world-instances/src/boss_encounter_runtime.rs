// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.72 active boss encounter runtime registry (`L15` / `#48`).
//!
//! Tracks live [`WotlkAnyBossEncounterLikeCpp`] state machines keyed by
//! `(map_id, instance_id, creature_guid)` across all **119** concrete WotLK bosses (13 modules),
//! applies resulting `SetInstanceBossState` transitions strictly *after* releasing the encounter
//! map lock (no nested mutexes with `INSTANCE_SCRIPT_REGISTRY`), and persists newly completed
//! (`Done`) boss encounters strictly outside any lock across `.await`.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use wow_ai::SummonListLikeCpp;
use wow_constants::Difficulty;
use wow_core::ObjectGuid;
use wow_persistence::{InstanceLockPersistenceOutcomeLikeCpp, InstanceLockPersistencePortLikeCpp};

use crate::boss_encounter_factory::{
    BossStateTransitionSummaryLikeCpp, WotlkAnyBossEncounterLikeCpp,
    apply_boss_encounter_state_actions_like_cpp,
};
use crate::boss_encounters::{BossEncounterActionLikeCpp, RaidDifficultyLikeCpp};
use crate::instance_script_persistence::persist_instance_script_state_like_cpp;

/// Canonical lookup key for one live engaged boss encounter instance.
pub type ActiveBossEncounterKeyLikeCpp = (u16, u32, ObjectGuid);

/// One queued non-instance-state boss encounter action waiting for post-tick delivery.
pub type PendingBossEncounterActionLikeCpp = (u16, u32, ObjectGuid, BossEncounterActionLikeCpp);

const MAX_PENDING_BOSS_ENCOUNTER_ACTIONS_LIKE_CPP: usize = 1024;

static PENDING_BOSS_ENCOUNTER_ACTIONS: LazyLock<
    Mutex<VecDeque<PendingBossEncounterActionLikeCpp>>,
> = LazyLock::new(|| Mutex::new(VecDeque::new()));

static PENDING_COMPLETED_DUNGEON_ENCOUNTERS: LazyLock<Mutex<VecDeque<(u16, u32, [u32; 4])>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

static PENDING_ENDED_DUNGEON_ENCOUNTERS: LazyLock<Mutex<VecDeque<(u16, u32)>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

static PENDING_STARTED_DUNGEON_ENCOUNTERS: LazyLock<Mutex<VecDeque<(u16, u32)>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

/// Convert a map's raw `Difficulty` (`u8`) into the closest [`RaidDifficultyLikeCpp`] bucket.
#[must_use]
pub const fn raid_difficulty_from_map_like_cpp(difficulty: u8) -> RaidDifficultyLikeCpp {
    if difficulty == Difficulty::Heroic as u8 || difficulty == Difficulty::Raid10HC as u8 {
        RaidDifficultyLikeCpp::Heroic10
    } else if difficulty == Difficulty::Raid25N as u8 || difficulty == Difficulty::NormalRaid as u8
    {
        RaidDifficultyLikeCpp::Normal25
    } else if difficulty == Difficulty::Raid25HC as u8 || difficulty == Difficulty::HeroicRaid as u8
    {
        RaidDifficultyLikeCpp::Heroic25
    } else {
        RaidDifficultyLikeCpp::Normal10
    }
}

/// Queue non-`SetInstanceBossState` boss encounter actions for post-tick delivery (capped so
/// headless map tests without a delivery consumer cannot grow unboundedly).
pub fn push_pending_boss_encounter_actions_like_cpp(
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
    actions: Vec<BossEncounterActionLikeCpp>,
) {
    if actions.is_empty() {
        return;
    }
    if let Ok(mut guard) = PENDING_BOSS_ENCOUNTER_ACTIONS.lock() {
        for action in actions {
            if matches!(
                action,
                BossEncounterActionLikeCpp::SetInstanceBossState { .. }
            ) {
                continue;
            }
            if guard.len() >= MAX_PENDING_BOSS_ENCOUNTER_ACTIONS_LIKE_CPP {
                let _ = guard.pop_front();
            }
            guard.push_back((map_id, instance_id, creature_guid, action));
        }
    }
}

/// Drain every queued boss encounter action in FIFO order for lock-free post-tick delivery.
#[must_use]
pub fn drain_pending_boss_encounter_actions_like_cpp() -> Vec<PendingBossEncounterActionLikeCpp> {
    PENDING_BOSS_ENCOUNTER_ACTIONS
        .lock()
        .ok()
        .map(|mut guard| guard.drain(..).collect())
        .unwrap_or_default()
}

/// Queue a newly completed `(map_id, instance_id, dungeon_encounter_id)` for post-tick
/// `CriteriaType::DefeatDungeonEncounter` (`165`) evaluation (`InstanceScript.cpp:441`),
/// capped at [`MAX_PENDING_BOSS_ENCOUNTER_ACTIONS_LIKE_CPP`].
pub fn push_pending_completed_dungeon_encounter_like_cpp(
    map_id: u16,
    instance_id: u32,
    dungeon_encounter_id: u32,
) {
    push_pending_completed_dungeon_encounters_like_cpp(
        map_id,
        instance_id,
        [dungeon_encounter_id, 0, 0, 0],
    );
}

/// Queue a newly completed `(map_id, instance_id, dungeon_encounter_ids)` (`BossInfo::DungeonEncounters[4]`)
/// so downstream criteria, `SMSG_BOSS_KILL`, and LFG `OnDungeonEncounterDone` can resolve all difficulty IDs.
pub fn push_pending_completed_dungeon_encounters_like_cpp(
    map_id: u16,
    instance_id: u32,
    dungeon_encounter_ids: [u32; 4],
) {
    if instance_id == 0 || !dungeon_encounter_ids.iter().any(|&id| id != 0) {
        return;
    }
    if let Ok(mut guard) = PENDING_COMPLETED_DUNGEON_ENCOUNTERS.lock() {
        if guard.len() >= MAX_PENDING_BOSS_ENCOUNTER_ACTIONS_LIKE_CPP {
            let _ = guard.pop_front();
        }
        guard.push_back((map_id, instance_id, dungeon_encounter_ids));
    }
}

/// Drain every queued completed dungeon encounter `(map_id, instance_id, [u32; 4])` in FIFO order.
#[must_use]
pub fn drain_pending_completed_dungeon_encounters_like_cpp() -> Vec<(u16, u32, [u32; 4])> {
    PENDING_COMPLETED_DUNGEON_ENCOUNTERS
        .lock()
        .ok()
        .map(|mut guard| guard.drain(..).collect())
        .unwrap_or_default()
}

/// Queue a `(map_id, instance_id)` whose boss encounter transitioned to `Fail` or `Done`
/// (even when `dungeon_encounter_id == None`) for post-tick `Unit::AtEndOfEncounter`
/// (`InstanceScript.cpp:424, 449`, `Unit.cpp:534-553`).
pub fn push_pending_ended_dungeon_encounter_like_cpp(map_id: u16, instance_id: u32) {
    if instance_id == 0 {
        return;
    }
    if let Ok(mut guard) = PENDING_ENDED_DUNGEON_ENCOUNTERS.lock() {
        if guard.len() >= MAX_PENDING_BOSS_ENCOUNTER_ACTIONS_LIKE_CPP {
            let _ = guard.pop_front();
        }
        guard.push_back((map_id, instance_id));
    }
}

/// Drain every queued ended dungeon encounter `(map_id, instance_id)` in FIFO order.
#[must_use]
pub fn drain_pending_ended_dungeon_encounters_like_cpp() -> Vec<(u16, u32)> {
    PENDING_ENDED_DUNGEON_ENCOUNTERS
        .lock()
        .ok()
        .map(|mut guard| guard.drain(..).collect())
        .unwrap_or_default()
}

/// Queue a `(map_id, instance_id)` whose boss encounter transitioned to `InProgress`
/// for post-tick `InitializeCombatResurrections` + `SMSG_INSTANCE_ENCOUNTER_START`
/// (`InstanceScript.cpp:405-416, 838-847`).
pub fn push_pending_started_dungeon_encounter_like_cpp(map_id: u16, instance_id: u32) {
    if instance_id == 0 {
        return;
    }
    if let Ok(mut guard) = PENDING_STARTED_DUNGEON_ENCOUNTERS.lock() {
        if guard.len() >= MAX_PENDING_BOSS_ENCOUNTER_ACTIONS_LIKE_CPP {
            let _ = guard.pop_front();
        }
        guard.push_back((map_id, instance_id));
    }
}

/// Drain every queued started dungeon encounter `(map_id, instance_id)` in FIFO order.
#[must_use]
pub fn drain_pending_started_dungeon_encounters_like_cpp() -> Vec<(u16, u32)> {
    PENDING_STARTED_DUNGEON_ENCOUNTERS
        .lock()
        .ok()
        .map(|mut guard| guard.drain(..).collect())
        .unwrap_or_default()
}

#[derive(Debug)]
struct ActiveBossEncounterEntry {
    encounter: WotlkAnyBossEncounterLikeCpp,
    summons: SummonListLikeCpp,
}

/// Shared registry owning active [`WotlkAnyBossEncounterLikeCpp`] state machines
/// and their tracked [`SummonListLikeCpp`] (`BossAI::summons`).
#[derive(Debug, Default)]
pub struct ActiveBossEncounterRegistryLikeCpp {
    active: HashMap<ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterEntry>,
}

static GLOBAL_ACTIVE_BOSS_ENCOUNTERS: LazyLock<Mutex<ActiveBossEncounterRegistryLikeCpp>> =
    LazyLock::new(|| Mutex::new(ActiveBossEncounterRegistryLikeCpp::default()));

/// Access the shared canonical [`ActiveBossEncounterRegistryLikeCpp`].
#[must_use]
pub fn global_active_boss_encounter_registry_like_cpp()
-> &'static Mutex<ActiveBossEncounterRegistryLikeCpp> {
    &GLOBAL_ACTIVE_BOSS_ENCOUNTERS
}

impl ActiveBossEncounterRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.active.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// Snapshot every currently active boss encounter key so callers can release this mutex
    /// before inspecting `MapManager`.
    #[must_use]
    pub fn active_keys_like_cpp(&self) -> Vec<ActiveBossEncounterKeyLikeCpp> {
        self.active.keys().copied().collect()
    }

    /// Remove every active boss encounter belonging to `(map_id, instance_id)` (e.g. on reset/unload).
    pub fn clear_instance_like_cpp(&mut self, map_id: u16, instance_id: u32) -> usize {
        let before = self.active.len();
        self.active
            .retain(|&(m, i, _), _| m != map_id || i != instance_id);
        before.saturating_sub(self.active.len())
    }
}

/// Engage (construct and register) the boss script for `npc_entry` if not already active,
/// release the registry lock, and apply its initial `SetInstanceBossState` (`InProgress`) actions.
/// Returns `None` if `npc_entry` has no boss script or if the creature is already actively engaged
/// (so a spell pull followed by a next-tick `aggro_committed_starts` does not reset timers).
#[must_use]
pub fn engage_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
    npc_entry: u32,
    difficulty: RaidDifficultyLikeCpp,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let key = (map_id, instance_id, creature_guid);
    let mut enc = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)?;
    let actions = {
        let mut guard = registry.lock().ok()?;
        if guard.active.contains_key(&key) {
            return None;
        }
        let actions = enc.on_engage_like_cpp();
        guard.active.insert(
            key,
            ActiveBossEncounterEntry {
                encounter: enc,
                summons: SummonListLikeCpp::new(),
            },
        );
        actions
    };
    Some(apply_boss_encounter_state_actions_like_cpp(
        instance_id,
        actions,
    ))
}

/// Register a spawned temporary creature GUID on an actively engaged boss's `SummonListLikeCpp`
/// (`BossAI::JustSummoned`, `ScriptedCreature.cpp:601-606`). Returns `false` if the boss is not
/// currently active (preventing leaked summon entries after an evade or death).
pub fn register_active_boss_encounter_summon_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    boss_guid: ObjectGuid,
    summon_guid: ObjectGuid,
) -> bool {
    let Ok(mut guard) = registry.lock() else {
        return false;
    };
    let Some(entry) = guard.active.get_mut(&(map_id, instance_id, boss_guid)) else {
        return false;
    };
    entry.summons.summon_like_cpp(summon_guid);
    true
}

/// Remove a despawned temporary creature GUID from an actively engaged boss's `SummonListLikeCpp`
/// (`BossAI::SummonedCreatureDespawn`, `ScriptedCreature.cpp:608-611`). Returns `true` if the boss
/// was active and tracked in the registry.
pub fn despawn_active_boss_encounter_summon_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    boss_guid: ObjectGuid,
    summon_guid: ObjectGuid,
) -> bool {
    let Ok(mut guard) = registry.lock() else {
        return false;
    };
    let Some(entry) = guard.active.get_mut(&(map_id, instance_id, boss_guid)) else {
        return false;
    };
    entry.summons.despawn_like_cpp(summon_guid);
    true
}

/// Advance an active boss encounter by `diff_ms` at `hp_pct` (`0..=100`), release the registry
/// lock, and apply any emitted `SetInstanceBossState` actions.
#[must_use]
pub fn tick_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
    diff_ms: u32,
    hp_pct: u8,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let actions = {
        let mut guard = registry.lock().ok()?;
        let entry = guard
            .active
            .get_mut(&(map_id, instance_id, creature_guid))?;
        entry.encounter.tick_like_cpp(diff_ms, hp_pct)
    };
    Some(apply_boss_encounter_state_actions_like_cpp(
        instance_id,
        actions,
    ))
}

/// Evade/reset and remove an active boss encounter, release the registry lock, and apply its
/// `Fail` transition to `INSTANCE_SCRIPT_REGISTRY`.
/// Returns `None` without removing the encounter if the boss is in a scripted evade-blocking phase
/// (such as The Lich King Phase 6 Frostmourne outro).
#[must_use]
pub fn evade_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let mut entry = {
        let mut guard = registry.lock().ok()?;
        if guard
            .active
            .get(&(map_id, instance_id, creature_guid))
            .is_some_and(|e| e.encounter.blocks_evade_like_cpp())
        {
            return None;
        }
        guard.active.remove(&(map_id, instance_id, creature_guid))?
    };
    let actions = entry.encounter.on_evade_like_cpp();
    let mut summary = apply_boss_encounter_state_actions_like_cpp(instance_id, actions);
    // C++ BossAI::_Reset (`ScriptedCreature.cpp:549`): `summons.DespawnAll()`.
    summary.summons_to_despawn = entry.summons.iter_like_cpp().collect();
    Some(summary)
}

/// Notify every other active boss encounter on `(map_id, instance_id)` that `dead_npc_entry`
/// (`dead_guid`) died, release the registry lock, and apply any emitted `SetInstanceBossState`
/// transitions (multi-boss / add-phase / hard-mode hooks).
#[must_use]
pub fn notify_related_creature_death_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    dead_guid: ObjectGuid,
    dead_npc_entry: u32,
) -> Vec<(ObjectGuid, BossStateTransitionSummaryLikeCpp)> {
    if dead_npc_entry == 0 {
        return Vec::new();
    }
    let collected: Vec<(ObjectGuid, Vec<BossEncounterActionLikeCpp>)> = {
        let Ok(mut guard) = registry.lock() else {
            return Vec::new();
        };
        guard
            .active
            .iter_mut()
            .filter_map(|(&(m, i, boss_guid), entry)| {
                if m != map_id || i != instance_id || boss_guid == dead_guid {
                    return None;
                }
                let actions = entry
                    .encounter
                    .on_related_creature_death_like_cpp(dead_npc_entry);
                (!actions.is_empty()).then_some((boss_guid, actions))
            })
            .collect()
    };
    collected
        .into_iter()
        .map(|(boss_guid, actions)| {
            (
                boss_guid,
                apply_boss_encounter_state_actions_like_cpp(instance_id, actions),
            )
        })
        .collect()
}

/// Complete and remove an active boss encounter on death, apply `Done` synchronously (no nested
/// lock), and return the transition summary (including `maps_to_persist` and `summons_to_despawn`).
#[must_use]
pub fn die_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let mut entry = {
        let mut guard = registry.lock().ok()?;
        guard.active.remove(&(map_id, instance_id, creature_guid))?
    };
    let actions = entry.encounter.on_death_like_cpp();
    let mut summary = apply_boss_encounter_state_actions_like_cpp(instance_id, actions);
    // C++ BossAI::_JustDied (`ScriptedCreature.cpp:558`): `summons.DespawnAll()`.
    summary.summons_to_despawn = entry.summons.iter_like_cpp().collect();
    Some(summary)
}

/// Complete and remove an active boss encounter on death and persist every newly `Done`
/// `InstanceScript` via `port` with ZERO lock held across `.await`.
pub async fn die_and_persist_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
    entrance_world_safe_loc_id: u32,
    port: &dyn InstanceLockPersistencePortLikeCpp,
) -> Option<(
    BossStateTransitionSummaryLikeCpp,
    Vec<(u16, InstanceLockPersistenceOutcomeLikeCpp)>,
)> {
    let summary = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, creature_guid)?;
    let mut persist_results = Vec::with_capacity(summary.maps_to_persist.len());
    for &persist_map_id in &summary.maps_to_persist {
        if let Some(outcome) = persist_instance_script_state_like_cpp(
            persist_map_id,
            instance_id,
            entrance_world_safe_loc_id,
            port,
        )
        .await
        {
            persist_results.push((persist_map_id, outcome));
        }
    }
    Some((summary, persist_results))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance_blueprints_more::INSTANCE_MAP_AHNKAHET_LIKE_CPP;
    use crate::{
        NPC_HERALD_VOLAZJ_LIKE_CPP, instance_script_clear_like_cpp,
        instance_script_completed_encounters_mask_like_cpp,
        instance_script_register_for_map_like_cpp,
    };

    #[test]
    fn runtime_registry_drives_engage_tick_evade_and_death_cleanly() {
        let reg = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
        let map_id = INSTANCE_MAP_AHNKAHET_LIKE_CPP;
        let instance_id = 61_972;
        let guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_HERALD_VOLAZJ_LIKE_CPP, 1);
        instance_script_clear_like_cpp(map_id, instance_id);
        assert!(instance_script_register_for_map_like_cpp(
            map_id,
            instance_id
        ));

        // Unknown NPC returns None without registering.
        assert!(
            engage_active_boss_encounter_like_cpp(
                &reg,
                map_id,
                instance_id,
                guid,
                1,
                RaidDifficultyLikeCpp::Normal10
            )
            .is_none()
        );
        assert!(reg.lock().unwrap().is_empty());

        // Engage -> tick -> evade removes encounter without marking Done.
        let s_eng = engage_active_boss_encounter_like_cpp(
            &reg,
            map_id,
            instance_id,
            guid,
            NPC_HERALD_VOLAZJ_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        assert!(s_eng.maps_to_persist.is_empty());
        assert_eq!(reg.lock().unwrap().len(), 1);
        // Duplicate engage while already active is a no-op (preserves timers across spell-pull + aggro tick).
        assert!(
            engage_active_boss_encounter_like_cpp(
                &reg,
                map_id,
                instance_id,
                guid,
                NPC_HERALD_VOLAZJ_LIKE_CPP,
                RaidDifficultyLikeCpp::Heroic10,
            )
            .is_none()
        );
        let s_tick =
            tick_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid, 1_000, 65)
                .unwrap();
        assert!(!s_tick.remaining_actions.is_empty());
        assert!(evade_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid).is_some());
        assert!(reg.lock().unwrap().is_empty());
        assert_eq!(
            instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
            0
        );

        // Re-engage -> die removes encounter and marks boss 4 Done (bit 1 << 4).
        let _ = engage_active_boss_encounter_like_cpp(
            &reg,
            map_id,
            instance_id,
            guid,
            NPC_HERALD_VOLAZJ_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let s_die = die_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid).unwrap();
        assert_eq!(s_die.maps_to_persist, vec![map_id]);
        assert!(reg.lock().unwrap().is_empty());
        assert_eq!(
            instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
            1 << 4
        );

        // Duplicate death returns None.
        assert!(die_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid).is_none());

        // clear_instance removes all active entries for that instance only.
        let _ = engage_active_boss_encounter_like_cpp(
            &reg,
            map_id,
            instance_id,
            guid,
            NPC_HERALD_VOLAZJ_LIKE_CPP,
            RaidDifficultyLikeCpp::Normal10,
        );
        assert_eq!(
            reg.lock()
                .unwrap()
                .clear_instance_like_cpp(map_id, instance_id + 1),
            0
        );
        assert_eq!(
            reg.lock()
                .unwrap()
                .clear_instance_like_cpp(map_id, instance_id),
            1
        );
        assert!(reg.lock().unwrap().is_empty());
        instance_script_clear_like_cpp(map_id, instance_id);

        // Pending completed dungeon encounters queue skips zero IDs and preserves FIFO order.
        let _ = drain_pending_completed_dungeon_encounters_like_cpp();
        push_pending_completed_dungeon_encounter_like_cpp(map_id, 0, 1118);
        push_pending_completed_dungeon_encounter_like_cpp(map_id, instance_id, 0);
        push_pending_completed_dungeon_encounter_like_cpp(map_id, instance_id, 1118);
        push_pending_completed_dungeon_encounter_like_cpp(map_id, instance_id, 1119);
        assert_eq!(
            drain_pending_completed_dungeon_encounters_like_cpp(),
            vec![
                (map_id, instance_id, [1118, 0, 0, 0]),
                (map_id, instance_id, [1119, 0, 0, 0]),
            ]
        );
        assert!(drain_pending_completed_dungeon_encounters_like_cpp().is_empty());

        let _ = drain_pending_ended_dungeon_encounters_like_cpp();
        push_pending_ended_dungeon_encounter_like_cpp(map_id, 0);
        push_pending_ended_dungeon_encounter_like_cpp(map_id, instance_id);
        assert_eq!(
            drain_pending_ended_dungeon_encounters_like_cpp(),
            vec![(map_id, instance_id)]
        );
        assert!(drain_pending_ended_dungeon_encounters_like_cpp().is_empty());
    }
}
