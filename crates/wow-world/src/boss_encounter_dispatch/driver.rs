// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Admitted boss encounter state-machine driver and post-lock persistence,
//! split from `boss_encounter_dispatch.rs` (`L15` / `#48`).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use wow_core::ObjectGuid;
use wow_persistence::InstanceLockPersistencePortLikeCpp;
use wow_world_core::session::{
    SharedCanonicalMapManager, remove_canonical_creature_map_object_on_locked_map_like_cpp,
};
use wow_world_creature::AdmittedCreatureCombatPhasesOutcomeLikeCpp;
use wow_world_instances::{
    ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterRegistryLikeCpp, EncounterStateLikeCpp,
    RaidDifficultyLikeCpp, SetBossStateOutcomeLikeCpp, die_active_boss_encounter_like_cpp,
    engage_active_boss_encounter_like_cpp, evade_active_boss_encounter_like_cpp,
    instance_script_register_for_map_like_cpp, persist_instance_script_state_like_cpp,
    push_pending_boss_encounter_actions_like_cpp,
    push_pending_completed_dungeon_encounters_like_cpp,
    push_pending_ended_dungeon_encounter_like_cpp, push_pending_started_dungeon_encounter_like_cpp,
    raid_difficulty_from_map_like_cpp, tick_active_boss_encounter_like_cpp,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct BossEncounterDispatchSummaryLikeCpp {
    pub(super) engaged: usize,
    pub(super) ticked: usize,
    pub(super) evaded: usize,
    pub(super) died: usize,
    pub(super) maps_to_persist: Vec<(u16, u32)>,
}

fn enqueue_completed_encounters_like_cpp(
    instance_id: u32,
    transitions: &[(u16, u32, SetBossStateOutcomeLikeCpp)],
) {
    for (t_map_id, _, outcome) in transitions {
        if !outcome.transitioned {
            continue;
        }
        if outcome
            .dungeon_encounters_completed
            .iter()
            .any(|&id| id != 0)
        {
            push_pending_completed_dungeon_encounters_like_cpp(
                *t_map_id,
                instance_id,
                outcome.dungeon_encounters_completed,
            );
        }
        if outcome.new_state == EncounterStateLikeCpp::InProgress {
            push_pending_started_dungeon_encounter_like_cpp(*t_map_id, instance_id);
        }
        if matches!(
            outcome.new_state,
            EncounterStateLikeCpp::Fail | EncounterStateLikeCpp::Done
        ) {
            push_pending_ended_dungeon_encounter_like_cpp(*t_map_id, instance_id);
        }
    }
}

pub(super) async fn persist_newly_done_maps_like_cpp(
    maps_to_persist: &[(u16, u32)],
    port: &dyn InstanceLockPersistencePortLikeCpp,
) -> usize {
    if maps_to_persist.is_empty() {
        return 0;
    }
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
    let mut persisted = 0usize;
    for &(map_id, instance_id) in maps_to_persist {
        if instance_id == 0 || !seen.insert((map_id, instance_id)) {
            continue;
        }
        if persist_instance_script_state_like_cpp(map_id, instance_id, 0, port)
            .await
            .is_some()
        {
            persisted += 1;
        }
    }
    persisted
}

pub(super) fn drive_admitted_boss_encounters_like_cpp(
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
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn drive_boss_encounter_events_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &Mutex<ActiveBossEncounterRegistryLikeCpp>,
    engages: &[ActiveBossEncounterKeyLikeCpp],
    evades: &[ActiveBossEncounterKeyLikeCpp],
    deaths: &[ActiveBossEncounterKeyLikeCpp],
    admitted_creatures: &[ActiveBossEncounterKeyLikeCpp],
    diff_ms: u32,
    enqueue_actions: bool,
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
        if !dead_set.is_empty() || (diff_ms > 0 && !admitted_creatures.is_empty()) {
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
    let mut one_shot_dead_snaps: HashMap<
        ActiveBossEncounterKeyLikeCpp,
        (u32, RaidDifficultyLikeCpp),
    > = HashMap::new();
    let mut tick_snaps: Vec<(u16, u32, ObjectGuid, u8)> = Vec::new();
    if (!engages.is_empty() || !active_before.is_empty() || !dead_set.is_empty())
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
            if !active_before.contains(&key) || dead_set.contains(&key) || evade_set.contains(&key)
            {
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
        for &(map_id, instance_id, guid) in &dead_set {
            let key = (map_id, instance_id, guid);
            if active_before.contains(&key) {
                continue;
            }
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                one_shot_dead_snaps.insert(
                    key,
                    (
                        creature.entry(),
                        raid_difficulty_from_map_like_cpp(entry.difficulty()),
                    ),
                );
            }
        }
    }

    // 3. Apply transitions strictly outside `MapManager` lock.
    for (map_id, instance_id, guid, npc_entry, difficulty) in engage_snaps {
        let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
        if let Some(res) = engage_active_boss_encounter_like_cpp(
            registry,
            map_id,
            instance_id,
            guid,
            npc_entry,
            difficulty,
        ) {
            summary.engaged += 1;
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    for (map_id, instance_id, guid, hp_pct) in tick_snaps {
        if let Some(res) = tick_active_boss_encounter_like_cpp(
            registry,
            map_id,
            instance_id,
            guid,
            diff_ms,
            hp_pct,
        ) {
            summary.ticked += 1;
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    let mut summons_to_despawn: Vec<(u16, u32, ObjectGuid)> = Vec::new();
    for (map_id, instance_id, guid) in evade_set {
        if let Some(res) = evade_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid)
        {
            summary.evaded += 1;
            for summon_guid in res.summons_to_despawn {
                summons_to_despawn.push((map_id, instance_id, summon_guid));
            }
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    for (map_id, instance_id, guid) in dead_set {
        let mut death_res = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid);
        if death_res.is_none()
            && let Some(&(npc_entry, difficulty)) =
                one_shot_dead_snaps.get(&(map_id, instance_id, guid))
        {
            let _ = instance_script_register_for_map_like_cpp(map_id, instance_id);
            if engage_active_boss_encounter_like_cpp(
                registry,
                map_id,
                instance_id,
                guid,
                npc_entry,
                difficulty,
            )
            .is_some()
            {
                // Intentionally skip enqueueing engage-only casts/summons for an already-dead boss.
                death_res = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid);
            }
        }
        if let Some(res) = death_res {
            summary.died += 1;
            for summon_guid in res.summons_to_despawn {
                summons_to_despawn.push((map_id, instance_id, summon_guid));
            }
            for persist_map_id in res.maps_to_persist {
                summary.maps_to_persist.push((persist_map_id, instance_id));
            }
            if enqueue_actions {
                enqueue_completed_encounters_like_cpp(instance_id, &res.transitions);
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    if !summons_to_despawn.is_empty()
        && let Ok(mut map_guard) = manager.lock()
    {
        for (map_id, instance_id, summon_guid) in summons_to_despawn {
            if summon_guid.is_creature() {
                remove_canonical_creature_map_object_on_locked_map_like_cpp(
                    &mut map_guard,
                    u32::from(map_id),
                    instance_id,
                    summon_guid,
                );
            }
        }
    }
    summary
}
