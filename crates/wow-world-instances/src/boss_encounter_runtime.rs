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

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_persistence::{InstanceLockPersistenceOutcomeLikeCpp, InstanceLockPersistencePortLikeCpp};

use crate::boss_encounter_factory::{
    BossStateTransitionSummaryLikeCpp, WotlkAnyBossEncounterLikeCpp,
    apply_boss_encounter_state_actions_like_cpp,
};
use crate::boss_encounters::RaidDifficultyLikeCpp;
use crate::instance_script_persistence::persist_instance_script_state_like_cpp;

/// Canonical lookup key for one live engaged boss encounter instance.
pub type ActiveBossEncounterKeyLikeCpp = (u16, u32, ObjectGuid);

/// Shared registry owning active [`WotlkAnyBossEncounterLikeCpp`] state machines.
#[derive(Debug, Default)]
pub struct ActiveBossEncounterRegistryLikeCpp {
    active: HashMap<ActiveBossEncounterKeyLikeCpp, WotlkAnyBossEncounterLikeCpp>,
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
        self.active.retain(|&(m, i, _), _| m != map_id || i != instance_id);
        before.saturating_sub(self.active.len())
    }
}

/// Engage (construct and register) the boss script for `npc_entry`, release the registry lock,
/// and apply its initial `SetInstanceBossState` (`InProgress`) actions.
#[must_use]
pub fn engage_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
    npc_entry: u32,
    difficulty: RaidDifficultyLikeCpp,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let mut enc = WotlkAnyBossEncounterLikeCpp::for_npc_entry_like_cpp(npc_entry, difficulty)?;
    let actions = enc.on_engage_like_cpp();
    if let Ok(mut guard) = registry.lock() {
        guard.active.insert((map_id, instance_id, creature_guid), enc);
    } else {
        return None;
    }
    Some(apply_boss_encounter_state_actions_like_cpp(instance_id, actions))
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
        let enc = guard.active.get_mut(&(map_id, instance_id, creature_guid))?;
        enc.tick_like_cpp(diff_ms, hp_pct)
    };
    Some(apply_boss_encounter_state_actions_like_cpp(instance_id, actions))
}

/// Evade/reset and remove an active boss encounter, release the registry lock, and apply its
/// `Fail` transition to `INSTANCE_SCRIPT_REGISTRY`.
#[must_use]
pub fn evade_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let mut enc = {
        let mut guard = registry.lock().ok()?;
        guard.active.remove(&(map_id, instance_id, creature_guid))?
    };
    let actions = enc.on_evade_like_cpp();
    Some(apply_boss_encounter_state_actions_like_cpp(instance_id, actions))
}

/// Complete and remove an active boss encounter on death, apply `Done` synchronously (no nested
/// lock), and return the transition summary (including `maps_to_persist`).
#[must_use]
pub fn die_active_boss_encounter_like_cpp(
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    map_id: u16,
    instance_id: u32,
    creature_guid: ObjectGuid,
) -> Option<BossStateTransitionSummaryLikeCpp> {
    let mut enc = {
        let mut guard = registry.lock().ok()?;
        guard.active.remove(&(map_id, instance_id, creature_guid))?
    };
    let actions = enc.on_death_like_cpp();
    Some(apply_boss_encounter_state_actions_like_cpp(instance_id, actions))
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
        assert!(instance_script_register_for_map_like_cpp(map_id, instance_id));

        // Unknown NPC returns None without registering.
        assert!(
            engage_active_boss_encounter_like_cpp(
                &reg, map_id, instance_id, guid, 1, RaidDifficultyLikeCpp::Normal10
            )
            .is_none()
        );
        assert!(reg.lock().unwrap().is_empty());

        // Engage -> tick -> evade removes encounter without marking Done.
        let s_eng = engage_active_boss_encounter_like_cpp(
            &reg, map_id, instance_id, guid, NPC_HERALD_VOLAZJ_LIKE_CPP, RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        assert!(s_eng.maps_to_persist.is_empty());
        assert_eq!(reg.lock().unwrap().len(), 1);
        let s_tick = tick_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid, 1_000, 65).unwrap();
        assert!(!s_tick.remaining_actions.is_empty());
        assert!(evade_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid).is_some());
        assert!(reg.lock().unwrap().is_empty());
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 0);

        // Re-engage -> die removes encounter and marks boss 4 Done (bit 1 << 4).
        let _ = engage_active_boss_encounter_like_cpp(
            &reg, map_id, instance_id, guid, NPC_HERALD_VOLAZJ_LIKE_CPP, RaidDifficultyLikeCpp::Heroic10,
        )
        .unwrap();
        let s_die = die_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid).unwrap();
        assert_eq!(s_die.maps_to_persist, vec![map_id]);
        assert!(reg.lock().unwrap().is_empty());
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 1 << 4);

        // Duplicate death returns None.
        assert!(die_active_boss_encounter_like_cpp(&reg, map_id, instance_id, guid).is_none());

        // clear_instance removes all active entries for that instance only.
        let _ = engage_active_boss_encounter_like_cpp(
            &reg, map_id, instance_id, guid, NPC_HERALD_VOLAZJ_LIKE_CPP, RaidDifficultyLikeCpp::Normal10,
        );
        assert_eq!(reg.lock().unwrap().clear_instance_like_cpp(map_id, instance_id + 1), 0);
        assert_eq!(reg.lock().unwrap().clear_instance_like_cpp(map_id, instance_id), 1);
        assert!(reg.lock().unwrap().is_empty());
        instance_script_clear_like_cpp(map_id, instance_id);
    }
}
