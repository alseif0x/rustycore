// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Admitted boss encounter state-machine driver and post-lock persistence,
//! split from `boss_encounter_dispatch.rs` (`L15` / `#48`).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use wow_core::ObjectGuid;
use wow_entities::GoState;
use wow_persistence::InstanceLockPersistencePortLikeCpp;
use wow_world_core::session::{
    SharedCanonicalMapManager, remove_canonical_creature_map_object_on_locked_map_like_cpp,
};
use wow_world_creature::AdmittedCreatureCombatPhasesOutcomeLikeCpp;
use wow_world_instances::{
    ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterRegistryLikeCpp, EncounterStateLikeCpp,
    RaidDifficultyLikeCpp, SetBossStateOutcomeLikeCpp, die_active_boss_encounter_like_cpp,
    drain_pending_instance_lock_persistence_plans_like_cpp, engage_active_boss_encounter_like_cpp,
    evade_active_boss_encounter_like_cpp, instance_script_register_doors_batch_like_cpp,
    instance_script_register_for_map_like_cpp, instance_script_resolve_door_guids_like_cpp,
    notify_related_creature_death_like_cpp, persist_instance_script_state_like_cpp,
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

fn collect_transition_door_updates_like_cpp(
    instance_id: u32,
    transitions: &[(u16, u32, SetBossStateOutcomeLikeCpp)],
    doors_to_update: &mut Vec<(u16, u32, ObjectGuid, bool)>,
) {
    if instance_id == 0 {
        return;
    }
    for (t_map_id, _, outcome) in transitions {
        if !outcome.transitioned || outcome.door_states.is_empty() {
            continue;
        }
        for (go_guid, is_open) in instance_script_resolve_door_guids_like_cpp(
            *t_map_id,
            instance_id,
            &outcome.door_states,
        ) {
            doors_to_update.push((*t_map_id, instance_id, go_guid, is_open));
        }
    }
}

pub(super) async fn persist_newly_done_maps_like_cpp(
    maps_to_persist: &[(u16, u32)],
    port: &dyn InstanceLockPersistencePortLikeCpp,
) -> usize {
    let pending_plans = drain_pending_instance_lock_persistence_plans_like_cpp();
    if maps_to_persist.is_empty() && pending_plans.is_empty() {
        return 0;
    }
    let mut persisted = 0usize;
    for plan in pending_plans {
        if !plan.is_empty() {
            let _ = port.commit_plan_like_cpp(plan).await;
            persisted += 1;
        }
    }
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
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

    // 2. Snapshot creature entries/difficulties/HP% and spawned door GameObjects under one short `MapManager` lock.
    let mut engage_snaps: Vec<(u16, u32, ObjectGuid, u32, RaidDifficultyLikeCpp)> = Vec::new();
    let mut one_shot_dead_snaps: HashMap<
        ActiveBossEncounterKeyLikeCpp,
        (u32, RaidDifficultyLikeCpp),
    > = HashMap::new();
    let mut dead_npc_entries: HashMap<ActiveBossEncounterKeyLikeCpp, u32> = HashMap::new();
    let mut spawned_gos_by_map: HashMap<(u16, u32), Vec<(u32, ObjectGuid)>> = HashMap::new();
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
                if instance_id != 0 {
                    spawned_gos_by_map
                        .entry((map_id, instance_id))
                        .or_insert_with(|| {
                            entry
                                .map()
                                .typed_game_object_guids_like_cpp()
                                .into_iter()
                                .filter_map(|go_guid| {
                                    let go_entry = entry
                                        .map()
                                        .get_typed_game_object(go_guid)?
                                        .world()
                                        .object()
                                        .entry();
                                    (go_entry != 0).then_some((go_entry, go_guid))
                                })
                                .collect()
                        });
                }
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
            if let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id)
                && let Some(creature) = entry.map().get_typed_creature(guid)
            {
                let npc_entry = creature.entry();
                dead_npc_entries.insert(key, npc_entry);
                if !active_before.contains(&key) {
                    one_shot_dead_snaps.insert(
                        key,
                        (
                            npc_entry,
                            raid_difficulty_from_map_like_cpp(entry.difficulty()),
                        ),
                    );
                }
                if instance_id != 0 {
                    spawned_gos_by_map
                        .entry((map_id, instance_id))
                        .or_insert_with(|| {
                            entry
                                .map()
                                .typed_game_object_guids_like_cpp()
                                .into_iter()
                                .filter_map(|go_guid| {
                                    let go_entry = entry
                                        .map()
                                        .get_typed_game_object(go_guid)?
                                        .world()
                                        .object()
                                        .entry();
                                    (go_entry != 0).then_some((go_entry, go_guid))
                                })
                                .collect()
                        });
                }
            }
        }
    }

    // 3. Apply transitions strictly outside `MapManager` lock.
    let mut doors_to_update: Vec<(u16, u32, ObjectGuid, bool)> = Vec::new();
    for ((map_id, instance_id), spawned_gos) in &spawned_gos_by_map {
        if instance_script_register_for_map_like_cpp(*map_id, *instance_id) {
            for (go_guid, is_open) in
                instance_script_register_doors_batch_like_cpp(*map_id, *instance_id, spawned_gos)
            {
                doors_to_update.push((*map_id, *instance_id, go_guid, is_open));
            }
        }
    }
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
            collect_transition_door_updates_like_cpp(
                instance_id,
                &res.transitions,
                &mut doors_to_update,
            );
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
            collect_transition_door_updates_like_cpp(
                instance_id,
                &res.transitions,
                &mut doors_to_update,
            );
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
    let mut summons_to_despawn: Vec<(u16, u32, ObjectGuid)> = Vec::new();
    for (map_id, instance_id, guid) in evade_set {
        if let Some(res) = evade_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid)
        {
            summary.evaded += 1;
            collect_transition_door_updates_like_cpp(
                instance_id,
                &res.transitions,
                &mut doors_to_update,
            );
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
            collect_transition_door_updates_like_cpp(
                instance_id,
                &res.transitions,
                &mut doors_to_update,
            );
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
        if let Some(&dead_npc_entry) = dead_npc_entries.get(&(map_id, instance_id, guid)) {
            for (boss_guid, rel_res) in notify_related_creature_death_like_cpp(
                registry,
                map_id,
                instance_id,
                guid,
                dead_npc_entry,
            ) {
                collect_transition_door_updates_like_cpp(
                    instance_id,
                    &rel_res.transitions,
                    &mut doors_to_update,
                );
                for persist_map_id in rel_res.maps_to_persist {
                    summary.maps_to_persist.push((persist_map_id, instance_id));
                }
                if enqueue_actions {
                    enqueue_completed_encounters_like_cpp(instance_id, &rel_res.transitions);
                    push_pending_boss_encounter_actions_like_cpp(
                        map_id,
                        instance_id,
                        boss_guid,
                        rel_res.remaining_actions,
                    );
                }
            }
        }
    }
    if (!summons_to_despawn.is_empty() || !doors_to_update.is_empty())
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
        for (map_id, instance_id, go_guid, is_open) in doors_to_update {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let target_state = if is_open {
                    GoState::Active
                } else {
                    GoState::Ready
                };
                let _ = map_entry
                    .map_mut()
                    .set_gameobject_go_state_like_cpp(go_guid, target_state);
            }
        }
    }
    summary
}
