// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.75 outer creature combat-loop wiring for [`ActiveBossEncounterRegistryLikeCpp`]
//! (`L15` / `#48`).
//!
//! Wraps [`wow_world_creature::run_admitted_creature_combat_phases_with_native_death`] in
//! `wow-world` (0 new `Cargo.toml` edges, 0 `world-server` lines added) and drives engage, tick,
//! evade, and death transitions against [`global_active_boss_encounter_registry_like_cpp`] across
//! all 119 concrete WotLK boss encounters.
//!
//! **Lock discipline:** never holds `MapManager`, `GLOBAL_ACTIVE_BOSS_ENCOUNTERS`, and
//! `INSTANCE_SCRIPT_REGISTRY` at the same time:
//! 1. Snapshot active encounter keys from `registry` (when `diff_ms > 0`), then drop `registry`.
//! 2. Snapshot creature entries/difficulties/HP% from `manager`, then drop `manager`.
//! 3. Execute idempotent `instance_script_register_for_map_like_cpp` + `engage`/`tick`/`evade`/`die`.
//!
//! **Boundary:** `BossEncounterActionLikeCpp` creature AI side-effects (e.g. `CastSpell`/`Talk`)
//! and async `SaveToDB` persistence of newly `Done` encounters remain outside this wrapper until
//! the outer map loop passes an `InstanceLockPersistencePortLikeCpp` and spell-action sink.

use std::collections::HashSet;
use std::sync::Mutex;

use wow_constants::Difficulty;
use wow_core::ObjectGuid;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_creature::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    AdmittedCreatureExecutionLikeCpp, MapPlayerCombatCallback, NativePlayerDeathFailure,
    SharedCreatureExecutionLeaseLikeCpp,
};
use wow_world_instances::{
    ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterRegistryLikeCpp, RaidDifficultyLikeCpp,
    die_active_boss_encounter_like_cpp, engage_active_boss_encounter_like_cpp,
    evade_active_boss_encounter_like_cpp, global_active_boss_encounter_registry_like_cpp,
    instance_script_register_for_map_like_cpp, tick_active_boss_encounter_like_cpp,
};

#[derive(Debug, Default, PartialEq, Eq)]
struct BossEncounterDispatchSummaryLikeCpp {
    engaged: usize,
    ticked: usize,
    evaded: usize,
    died: usize,
    maps_to_persist: Vec<(u16, u32)>,
}

const fn raid_difficulty_from_map_like_cpp(difficulty: u8) -> RaidDifficultyLikeCpp {
    if difficulty == Difficulty::Heroic as u8 || difficulty == Difficulty::Raid10HC as u8 {
        RaidDifficultyLikeCpp::Heroic10
    } else if difficulty == Difficulty::Raid25N as u8 || difficulty == Difficulty::NormalRaid as u8 {
        RaidDifficultyLikeCpp::Normal25
    } else if difficulty == Difficulty::Raid25HC as u8 || difficulty == Difficulty::HeroicRaid as u8
    {
        RaidDifficultyLikeCpp::Heroic25
    } else {
        RaidDifficultyLikeCpp::Normal10
    }
}

/// Run the admitted creature combat phases and forward committed engage/tick/evade/death events
/// for WotLK boss creatures to the canonical [`ActiveBossEncounterRegistryLikeCpp`].
pub async fn run_admitted_creature_combat_phases_with_native_death(
    admission: &AdmittedCreatureExecutionLikeCpp,
    manager: &SharedCanonicalMapManager,
    lease: &SharedCreatureExecutionLeaseLikeCpp,
    inputs: AdmittedCreatureCombatPhaseInputsLikeCpp<'_>,
    combat_call: &mut MapPlayerCombatCallback<'_>,
    submit_respawns: &mut (
             dyn FnMut(&mut Vec<wow_persistence::RespawnPersistenceMutationLikeCpp>) + Send
         ),
) -> Result<AdmittedCreatureCombatPhasesOutcomeLikeCpp, NativePlayerDeathFailure> {
    let outcome = wow_world_creature::run_admitted_creature_combat_phases_with_native_death(
        admission,
        manager,
        lease,
        inputs,
        combat_call,
        submit_respawns,
    )
    .await?;
    if outcome.executed_like_cpp() {
        let _ = drive_admitted_boss_encounters_like_cpp(
            &outcome,
            manager,
            global_active_boss_encounter_registry_like_cpp(),
        );
    }
    Ok(outcome)
}

fn drive_admitted_boss_encounters_like_cpp(
    outcome: &AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
) -> BossEncounterDispatchSummaryLikeCpp {
    let has_melee_kill = outcome
        .player_melee
        .commands
        .iter()
        .any(|cmd| cmd.killed_creature.is_some());
    let has_transitions = !outcome.aggro_committed_starts.is_empty()
        || !outcome.aggro_committed_stops.is_empty()
        || has_melee_kill
        || !outcome.lifecycle.died_guids_like_cpp.is_empty();
    let has_active_for_tick = outcome.admitted_diff_ms > 0
        && !outcome.admitted_creatures.is_empty()
        && registry.lock().ok().is_some_and(|g| !g.is_empty());
    if !has_transitions && !has_active_for_tick {
        return BossEncounterDispatchSummaryLikeCpp::default();
    }

    let engages: Vec<_> = outcome
        .aggro_committed_starts
        .iter()
        .map(|cmd| (cmd.map_id, cmd.instance_id, cmd.attacker_guid))
        .collect();
    let evades: Vec<_> = outcome
        .aggro_committed_stops
        .iter()
        .map(|cmd| (cmd.map_id, cmd.instance_id, cmd.attacker_guid))
        .collect();
    let mut deaths: Vec<_> = outcome.lifecycle.died_guids_like_cpp.clone();
    for cmd in &outcome.player_melee.commands {
        if let Some(kill) = &cmd.killed_creature {
            deaths.push((cmd.map_id, cmd.instance_id, kill.creature_guid));
        }
    }

    drive_boss_encounter_events_like_cpp(
        manager,
        registry,
        &engages,
        &evades,
        &deaths,
        &outcome.admitted_creatures,
        outcome.admitted_diff_ms,
    )
}

fn drive_boss_encounter_events_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    engages: &[ActiveBossEncounterKeyLikeCpp],
    evades: &[ActiveBossEncounterKeyLikeCpp],
    deaths: &[ActiveBossEncounterKeyLikeCpp],
    admitted_creatures: &[ActiveBossEncounterKeyLikeCpp],
    diff_ms: u32,
) -> BossEncounterDispatchSummaryLikeCpp {
    let mut summary = BossEncounterDispatchSummaryLikeCpp::default();
    let dead_set: HashSet<ActiveBossEncounterKeyLikeCpp> = deaths.iter().copied().collect();
    let evade_set: HashSet<ActiveBossEncounterKeyLikeCpp> = evades
        .iter()
        .copied()
        .filter(|key| !dead_set.contains(key))
        .collect();

    // 1. Snapshot active keys before locking `MapManager` (no nested mutexes).
    let active_before: HashSet<ActiveBossEncounterKeyLikeCpp> =
        if diff_ms > 0 && !admitted_creatures.is_empty() {
            registry
                .lock()
                .ok()
                .map(|g| g.active_keys_like_cpp().into_iter().collect())
                .unwrap_or_default()
        } else {
            HashSet::new()
        };

    // 2. Snapshot creature entries/difficulties/HP% under a single short `MapManager` lock.
    let mut engage_snaps: Vec<(u16, u32, ObjectGuid, u32, RaidDifficultyLikeCpp)> = Vec::new();
    let mut tick_snaps: Vec<(u16, u32, ObjectGuid, u8)> = Vec::new();
    if (!engages.is_empty() || !active_before.is_empty())
        && let Ok(map_guard) = manager.lock()
    {
        let mut seen_engages: HashSet<ActiveBossEncounterKeyLikeCpp> = HashSet::new();
        for &(map_id, instance_id, guid) in engages {
            let key = (map_id, instance_id, guid);
            if dead_set.contains(&key) || !seen_engages.insert(key) {
                continue;
            }
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                engage_snaps.push((
                    map_id,
                    instance_id,
                    guid,
                    creature.entry(),
                    raid_difficulty_from_map_like_cpp(entry.difficulty()),
                ));
            }
        }
        for &(map_id, instance_id, guid) in admitted_creatures {
            let key = (map_id, instance_id, guid);
            if !active_before.contains(&key) || dead_set.contains(&key) || evade_set.contains(&key) {
                continue;
            }
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                let data = creature.unit().data();
                let hp_pct = if data.max_health == 0 {
                    0
                } else {
                    ((u128::from(data.health) * 100) / u128::from(data.max_health)).min(100) as u8
                };
                tick_snaps.push((map_id, instance_id, guid, hp_pct));
            }
        }
    }

    // 3. Apply transitions strictly outside `MapManager` lock.
    for (map_id, instance_id, guid, npc_entry, difficulty) in engage_snaps {
        let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
        if engage_active_boss_encounter_like_cpp(
            registry, map_id, instance_id, guid, npc_entry, difficulty,
        )
        .is_some()
        {
            summary.engaged += 1;
        }
    }
    for (map_id, instance_id, guid, hp_pct) in tick_snaps {
        if tick_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid, diff_ms, hp_pct)
            .is_some()
        {
            summary.ticked += 1;
        }
    }
    for (map_id, instance_id, guid) in evade_set {
        if evade_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid).is_some() {
            summary.evaded += 1;
        }
    }
    for (map_id, instance_id, guid) in dead_set {
        if let Some(res) = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid) {
            summary.died += 1;
            for persist_map_id in res.maps_to_persist {
                summary.maps_to_persist.push((persist_map_id, instance_id));
            }
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use wow_entities::{Creature, MapObjectRecord};
    use wow_map::MapManager;
    use wow_world_instances::{
        INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP, NPC_LOKEN_LIKE_CPP,
        instance_script_clear_like_cpp, instance_script_completed_encounters_mask_like_cpp,
    };

    #[test]
    fn boss_encounter_dispatch_drives_engage_tick_evade_and_death_on_map_manager() {
        let map_id = INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP;
        let instance_id = 60_275;
        let loken_guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LOKEN_LIKE_CPP, 1);
        instance_script_clear_like_cpp(map_id, instance_id);

        let mut raw_manager = MapManager::new(300_000, 10);
        let mut loken = Creature::new(false);
        loken.unit_mut().world_mut().object_mut().create(loken_guid);
        loken.unit_mut().world_mut().object_mut().set_entry(NPC_LOKEN_LIKE_CPP);
        loken.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
        loken.unit_mut().set_max_health(1_000);
        loken.unit_mut().set_health(500);
        raw_manager
            .create_world_map(u32::from(map_id), instance_id)
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec"))
            .expect("add");
        let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));
        let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
        let key = (map_id, instance_id, loken_guid);

        // Engage auto-registers the WotLK InstanceScript blueprint if absent.
        let s_eng = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[key], 1_000);
        assert_eq!((s_eng.engaged, s_eng.ticked), (1, 0));

        // Next tick advances the active encounter.
        let s_tick = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[], &[key], 1_000);
        assert_eq!(s_tick.ticked, 1);

        // Evade clears encounter without marking Done.
        let s_evade = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[key], &[], &[key], 1_000);
        assert_eq!((s_evade.evaded, s_evade.ticked), (1, 0));
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 0);

        // Re-engage then die marks Loken (boss_id 3) Done and surfaces (map_id, instance_id) for save.
        let _ = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[], 0);
        let s_die = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[key, key], &[], 0);
        assert_eq!(s_die.died, 1);
        assert_eq!(s_die.maps_to_persist, vec![(map_id, instance_id)]);
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 1 << 3);

        instance_script_clear_like_cpp(map_id, instance_id);
    }
}
