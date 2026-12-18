// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.75/P2.78 outer creature combat-loop wiring for
//! [`ActiveBossEncounterRegistryLikeCpp`] (`L15` / `#48`).
//!
//! Wraps [`wow_world_creature::run_admitted_creature_combat_phases_with_native_death`] and
//! [`wow_world_creature::deliver_admitted_creature_lifecycle_talks_like_cpp`] in `wow-world`
//! (0 new `Cargo.toml` edges, 0 `session/mod.rs` lines added):
//! - Drives engage, tick, evade, and death transitions against
//!   [`global_active_boss_encounter_registry_like_cpp`] across all 119 concrete WotLK bosses.
//! - Queues non-`SetInstanceBossState` actions into `wow-world-instances`'s capped FIFO buffer
//!   (shared with session-side spell pulls in `wow-world-application/src/creature_damage.rs`).
//! - Persists deduplicated newly `Done` `(map_id, instance_id)` entries asynchronously via
//!   [`persist_instance_script_state_like_cpp`] with zero locks held across `.await`.
//! - Drains queued `Talk` and `CastSpell` actions during lifecycle delivery via
//!   [`creature_ai_talk_like_cpp`] and [`execute_smart_pending_casts_like_cpp`] (reusing
//!   `catalogs.spell_store`).
//!
//! **Lock discipline:** never holds `MapManager`, `GLOBAL_ACTIVE_BOSS_ENCOUNTERS`, and
//! `INSTANCE_SCRIPT_REGISTRY` at the same time, and never holds any lock across `.await` or
//! packet delivery.
//!
//! **Recorded boundaries:**
//! - `SummonCreature` reuses [`summon_temporary_creature_like_cpp`] (hardcoded `1000` HP, no
//!   `CreatureTemplate` lookup, no `UpdateObject` create packet, no evade-despawn tracking).
//! - One-shot kills on unengaged bosses (both spell kills via `died_guids_like_cpp` and melee
//!   kills via `killed_creature`) engage-and-die in one non-nested pass while the creature stays
//!   on `Map`, without enqueueing engage-only casts/summons for the already-dead boss.
//! - `TriggerGameEvent` (e.g. Patchwerk `10286`) is C++ `GameEvents::Trigger`
//!   (`ZoneScript::ProcessEvent` / `ScriptMgr::OnEventTrigger` / timed criteria, `GameEventSender.cpp:28-72`),
//!   not `GameEventMgr::StartEvent` (`wow-game-events`); no canonical `ProcessEvent` sink exists yet.
//! - `EnterPhase` is already applied to the boss state machine's internal phase on emission.
//! - `SpellStart`/`SpellGo` wire broadcast and aura application inside
//!   `execute_smart_pending_casts_like_cpp` remain deferred (`SpellXSpellVisual`, `SpellCooldowns`
//!   GCD flags in `CreatureAggroConfigLikeCpp`, and `RecipientRule::NearbyVisibleDurableSpellCast`
//!   visibility/full-log routing are not carried by `PostLifecycleTalksHookLikeCpp`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use wow_core::ObjectGuid;
use wow_persistence::InstanceLockPersistencePortLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_creature::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    AdmittedCreatureExecutionLikeCpp, CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp,
    CreatureTextSpeakerLikeCpp, MapPlayerCombatCallback, NativePlayerDeathFailure,
    PostLifecycleTalksHookLikeCpp, SharedCreatureExecutionLeaseLikeCpp,
    SmartScriptPendingCastLikeCpp, creature_ai_talk_like_cpp,
    execute_smart_pending_casts_like_cpp, summon_temporary_creature_like_cpp,
};
use wow_world_instances::{
    ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterRegistryLikeCpp, BossEncounterActionLikeCpp,
    BossSpellTargetLikeCpp, PendingBossEncounterActionLikeCpp, RaidDifficultyLikeCpp,
    die_active_boss_encounter_like_cpp, drain_pending_boss_encounter_actions_like_cpp,
    engage_active_boss_encounter_like_cpp, evade_active_boss_encounter_like_cpp,
    global_active_boss_encounter_registry_like_cpp, instance_script_register_for_map_like_cpp,
    persist_instance_script_state_like_cpp, push_pending_boss_encounter_actions_like_cpp,
    raid_difficulty_from_map_like_cpp, tick_active_boss_encounter_like_cpp,
};

#[derive(Debug, Default, PartialEq, Eq)]
struct BossEncounterDispatchSummaryLikeCpp {
    engaged: usize,
    ticked: usize,
    evaded: usize,
    died: usize,
    maps_to_persist: Vec<(u16, u32)>,
}

/// Run the admitted creature combat phases, forward committed engage/tick/evade/death events
/// for WotLK boss creatures to the canonical [`ActiveBossEncounterRegistryLikeCpp`], and persist
/// newly `Done` `InstanceScript` states outside every lock when `persistence` is provided.
#[allow(clippy::too_many_arguments)]
pub async fn run_admitted_creature_combat_phases_with_native_death(
    admission: &AdmittedCreatureExecutionLikeCpp,
    manager: &SharedCanonicalMapManager,
    lease: &SharedCreatureExecutionLeaseLikeCpp,
    inputs: AdmittedCreatureCombatPhaseInputsLikeCpp<'_>,
    combat_call: &mut MapPlayerCombatCallback<'_>,
    submit_respawns: &mut (
             dyn FnMut(&mut Vec<wow_persistence::RespawnPersistenceMutationLikeCpp>) + Send
         ),
    persistence: Option<&dyn InstanceLockPersistencePortLikeCpp>,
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
        let summary = drive_admitted_boss_encounters_like_cpp(
            &outcome,
            manager,
            global_active_boss_encounter_registry_like_cpp(),
        );
        if let Some(port) = persistence {
            let _ = persist_newly_done_maps_like_cpp(&summary.maps_to_persist, port).await;
        }
    }
    Ok(outcome)
}

/// Build the post-lifecycle delivery hook attached to [`CreatureTextCatalogsLikeCpp`].
/// Keeps `PlayerRegistry` access strictly inside `wow-world-creature` while draining queued
/// [`BossEncounterActionLikeCpp`] `Talk` and `CastSpell` actions from `wow-world-instances`.
#[must_use]
pub fn boss_encounter_post_lifecycle_hook_like_cpp() -> PostLifecycleTalksHookLikeCpp {
    Arc::new(|catalogs, manager, snapshot_recipients, creature_names| {
        let pending = drain_pending_boss_encounter_actions_like_cpp();
        if pending.is_empty() {
            return Vec::new();
        }
        let (deliveries, _casts) = collect_boss_encounter_action_deliveries_like_cpp(
            catalogs,
            manager,
            snapshot_recipients,
            creature_names,
            pending,
        );
        deliveries
    })
}

async fn persist_newly_done_maps_like_cpp(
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

fn collect_boss_encounter_action_deliveries_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    snapshot_recipients: &dyn Fn() -> Vec<PlayerCreatureTextRecipientLikeCpp>,
    creature_names: Option<&HashMap<u32, String>>,
    pending: Vec<PendingBossEncounterActionLikeCpp>,
) -> (Vec<CreatureTextDeliveryLikeCpp>, usize) {
    let want_talks = !catalogs.texts.is_empty()
        && pending
            .iter()
            .any(|(_, _, _, a)| matches!(a, BossEncounterActionLikeCpp::Talk { .. }));
    let recipients = if want_talks {
        snapshot_recipients()
    } else {
        Vec::new()
    };

    let mut deliveries = Vec::new();
    let mut pending_casts = Vec::new();
    let mut cast_seq = 0usize;
    let mut casts_executed = 0usize;

    if let Ok(mut map_guard) = manager.lock() {
        for (map_id, instance_id, guid, action) in pending {
            match action {
                BossEncounterActionLikeCpp::Talk { text_id } => {
                    if !want_talks || recipients.is_empty() {
                        continue;
                    }
                    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                    else {
                        continue;
                    };
                    let _ = map_entry
                        .map_mut()
                        .with_creature_mut_like_cpp(guid, |creature| {
                            let entry = creature.entry();
                            let name = creature_names
                                .and_then(|names| names.get(&entry))
                                .cloned()
                                .unwrap_or_else(|| format!("Creature {entry}"));
                            let speaker = CreatureTextSpeakerLikeCpp {
                                guid,
                                entry,
                                name,
                                gender: creature.unit().data().sex,
                                map_id,
                                instance_id,
                                zone_id: 0,
                                area_id: 0,
                                position: creature.position(),
                            };
                            let out = creature_ai_talk_like_cpp(
                                creature,
                                &speaker,
                                text_id,
                                None,
                                catalogs,
                                &recipients,
                            );
                            deliveries.extend(out.deliveries);
                        });
                }
                BossEncounterActionLikeCpp::CastSpell {
                    spell_id, target, ..
                } => {
                    if spell_id == 0 {
                        continue;
                    }
                    let (self_cast, invoker_cast, invoker_guid) = match target {
                        BossSpellTargetLikeCpp::SelfUnit => (true, false, None),
                        BossSpellTargetLikeCpp::CurrentVictim => (false, false, None),
                        BossSpellTargetLikeCpp::OffTankHatefulStrike
                        | BossSpellTargetLikeCpp::RandomPlayer => {
                            let chosen = map_guard
                                .find_map(u32::from(map_id), instance_id)
                                .and_then(|m| m.map().get_typed_creature(guid))
                                .and_then(|c| {
                                    let threat = c.unit().subsystems().combat.sorted_threat_guids();
                                    let attacking = c.unit().attacking();
                                    if matches!(target, BossSpellTargetLikeCpp::OffTankHatefulStrike)
                                    {
                                        threat
                                            .get(1)
                                            .copied()
                                            .or_else(|| threat.first().copied())
                                            .or(attacking)
                                    } else {
                                        let players: Vec<ObjectGuid> = threat
                                            .iter()
                                            .copied()
                                            .filter(ObjectGuid::is_player)
                                            .collect();
                                        let pool = if players.is_empty() {
                                            &threat
                                        } else {
                                            &players
                                        };
                                        pool.get(cast_seq % pool.len().max(1))
                                            .copied()
                                            .or(attacking)
                                    }
                                });
                            cast_seq = cast_seq.wrapping_add(1);
                            (false, true, chosen)
                        }
                    };
                    pending_casts.push(SmartScriptPendingCastLikeCpp {
                        map_id,
                        instance_id,
                        caster_guid: guid,
                        spell_id,
                        cast_flags: 0,
                        self_cast,
                        invoker_cast,
                        invoker_guid,
                    });
                }
                BossEncounterActionLikeCpp::SummonCreature { entry, count } => {
                    if entry == 0 || count == 0 {
                        continue;
                    }
                    for _ in 0..count {
                        let _ = summon_temporary_creature_like_cpp(
                            &mut map_guard,
                            map_id,
                            instance_id,
                            guid,
                            entry,
                            None,
                            0,
                            true,
                            None,
                        );
                    }
                }
                BossEncounterActionLikeCpp::TriggerGameEvent { event_id } => {
                    tracing::debug!(
                        map_id,
                        instance_id,
                        %guid,
                        event_id,
                        "boss encounter TriggerGameEvent deferred (requires GameEvents::Trigger / ZoneScript::ProcessEvent)"
                    );
                }
                BossEncounterActionLikeCpp::EnterPhase { phase } => {
                    tracing::trace!(
                        map_id,
                        instance_id,
                        %guid,
                        phase,
                        "boss encounter EnterPhase transition applied on state machine"
                    );
                }
                BossEncounterActionLikeCpp::SetInstanceBossState { .. } => {}
            }
        }
        if !pending_casts.is_empty() {
            casts_executed = execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &pending_casts,
                catalogs.spell_store.as_deref(),
            )
            .len();
        }
    }

    (deliveries, casts_executed)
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
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn drive_boss_encounter_events_like_cpp(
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
    let mut one_shot_dead_snaps: HashMap<ActiveBossEncounterKeyLikeCpp, (u32, RaidDifficultyLikeCpp)> =
        HashMap::new();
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
            registry, map_id, instance_id, guid, npc_entry, difficulty,
        ) {
            summary.engaged += 1;
            if enqueue_actions {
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
            registry, map_id, instance_id, guid, diff_ms, hp_pct,
        ) {
            summary.ticked += 1;
            if enqueue_actions {
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    for (map_id, instance_id, guid) in evade_set {
        if let Some(res) =
            evade_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid)
        {
            summary.evaded += 1;
            if enqueue_actions {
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
                registry, map_id, instance_id, guid, npc_entry, difficulty,
            )
            .is_some()
            {
                // Intentionally skip enqueueing engage-only casts/summons for an already-dead boss.
                death_res = die_active_boss_encounter_like_cpp(registry, map_id, instance_id, guid);
            }
        }
        if let Some(res) = death_res {
            summary.died += 1;
            for persist_map_id in res.maps_to_persist {
                summary.maps_to_persist.push((persist_map_id, instance_id));
            }
            if enqueue_actions {
                push_pending_boss_encounter_actions_like_cpp(
                    map_id,
                    instance_id,
                    guid,
                    res.remaining_actions,
                );
            }
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
    use wow_entities::{Creature, MapObjectRecord};
    use wow_map::MapManager;
    use wow_persistence::{
        InstanceLockPersistenceLoadOutcomeLikeCpp, InstanceLockPersistenceOutcomeLikeCpp,
        InstanceLockPersistencePlanLikeCpp, PersistenceFutureLikeCpp,
    };
    use wow_world_instances::{
        INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP, NPC_LOKEN_LIKE_CPP,
        instance_script_clear_like_cpp, instance_script_completed_encounters_mask_like_cpp,
    };

    struct CountingPort(AtomicUsize);
    impl InstanceLockPersistencePortLikeCpp for CountingPort {
        fn load_all_like_cpp<'a>(
            &'a self,
        ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceLoadOutcomeLikeCpp> {
            Box::pin(async {
                InstanceLockPersistenceLoadOutcomeLikeCpp::Loaded {
                    shared_rows: Vec::new(),
                    character_rows: Vec::new(),
                }
            })
        }
        fn commit_plan_like_cpp<'a>(
            &'a self,
            _plan: InstanceLockPersistencePlanLikeCpp,
        ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceOutcomeLikeCpp> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { InstanceLockPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn boss_encounter_dispatch_drives_lifecycle_dedup_save_and_cast_delivery() {
        let map_id = INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP;
        let instance_id = 60_278;
        let loken_guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LOKEN_LIKE_CPP, 1);
        let target_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 1001, 2);
        instance_script_clear_like_cpp(map_id, instance_id);

        let mut raw_manager = MapManager::new(300_000, 10);
        let mut loken = Creature::new(false);
        loken.unit_mut().world_mut().object_mut().create(loken_guid);
        loken.unit_mut().world_mut().object_mut().set_entry(NPC_LOKEN_LIKE_CPP);
        loken.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
        loken.unit_mut().set_max_health(1_000);
        loken.unit_mut().set_health(500);
        loken.set_faction(14);
        loken.unit_mut().set_attacking(Some(target_guid));

        let mut target = Creature::new(false);
        target.unit_mut().world_mut().object_mut().create(target_guid);
        target.unit_mut().world_mut().object_mut().set_entry(1001);
        target.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
        target.unit_mut().set_max_health(500);
        target.unit_mut().set_health(500);

        let entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
        entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec")).expect("add");
        entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(target).expect("rec")).expect("add");
        let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));
        let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
        let key = (map_id, instance_id, loken_guid);

        // Engage auto-registers blueprint; duplicate engage while active is ignored.
        let s_eng = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[key], 1_000, false);
        assert_eq!((s_eng.engaged, s_eng.ticked), (1, 0));
        let s_dup = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[key], 1_000, false);
        assert_eq!((s_dup.engaged, s_dup.ticked), (0, 1));

        // Evade clears encounter without marking Done.
        let s_evade = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[key], &[], &[key], 1_000, false);
        assert_eq!((s_evade.evaded, s_evade.ticked), (1, 0));
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 0);

        // Deliver queued CastSpell against current victim using catalogs.spell_store.
        let mut spells = wow_data::SpellStore::new();
        spells.insert(
            52_921,
            wow_data::SpellInfo {
                spell_id: 52_921,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 120,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![wow_data::SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 120,
                    ..Default::default()
                }],
            },
        );
        let catalogs = CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(Arc::new(spells));
        let (deliveries, casts) = collect_boss_encounter_action_deliveries_like_cpp(
            &catalogs,
            &manager,
            &Vec::new,
            None,
            vec![(
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::CastSpell {
                    spell_id: 52_921,
                    target: BossSpellTargetLikeCpp::CurrentVictim,
                    triggered: false,
                },
            )],
        );
        assert!(deliveries.is_empty());
        assert_eq!(casts, 1);
        let remaining_hp = manager
            .lock()
            .unwrap()
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_creature(target_guid)
            .unwrap()
            .unit()
            .data()
            .health;
        assert_eq!(remaining_hp, 380);

        // Re-engage then die -> deduplicated async SaveToDB runs once and skips instance_id 0.
        let _ = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[], 0, false);
        let s_die = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[key, key], &[], 0, false);
        assert_eq!(s_die.died, 1);
        assert_eq!(s_die.maps_to_persist, vec![(map_id, instance_id)]);
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 1 << 3);

        let port = CountingPort(AtomicUsize::new(0));
        let saved = persist_newly_done_maps_like_cpp(
            &[(map_id, 0), (map_id, instance_id), (map_id, instance_id)],
            &port,
        )
        .await;
        assert_eq!(saved, 1);
        assert_eq!(port.0.load(Ordering::SeqCst), 1);

        instance_script_clear_like_cpp(map_id, instance_id);
    }

    #[test]
    fn boss_encounter_dispatch_summons_adds_and_completes_oneshot_unengaged_boss_kills() {
        let map_id = INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP;
        let instance_id = 60_279;
        let loken_guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LOKEN_LIKE_CPP, 10);
        let trash_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 1001, 11);
        let victim_guid = ObjectGuid::create_player(1, 500);
        instance_script_clear_like_cpp(map_id, instance_id);

        let mut raw_manager = MapManager::new(300_000, 10);
        let mut loken = Creature::new(false);
        loken.unit_mut().world_mut().object_mut().create(loken_guid);
        loken.unit_mut().world_mut().object_mut().set_entry(NPC_LOKEN_LIKE_CPP);
        loken.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
        loken.set_faction(14);
        loken.unit_mut().set_attacking(Some(victim_guid));

        let mut trash = Creature::new(false);
        trash.unit_mut().world_mut().object_mut().create(trash_guid);
        trash.unit_mut().world_mut().object_mut().set_entry(1001);
        trash.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");

        let map_entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
        map_entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec")).expect("add");
        map_entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(trash).expect("rec")).expect("add");
        let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));

        // 1. SummonCreature spawns `count` adds inheriting faction and attacking boss victim;
        //    TriggerGameEvent & EnterPhase consume cleanly without spawning or delivering.
        let catalogs = CreatureTextCatalogsLikeCpp::default();
        let (deliveries, casts) = collect_boss_encounter_action_deliveries_like_cpp(
            &catalogs,
            &manager,
            &Vec::new,
            None,
            vec![
                (map_id, instance_id, loken_guid, BossEncounterActionLikeCpp::SummonCreature { entry: 99_901, count: 2 }),
                (map_id, instance_id, loken_guid, BossEncounterActionLikeCpp::TriggerGameEvent { event_id: 10_286 }),
                (map_id, instance_id, loken_guid, BossEncounterActionLikeCpp::EnterPhase { phase: 2 }),
            ],
        );
        assert!(deliveries.is_empty());
        assert_eq!(casts, 0);
        {
            let guard = manager.lock().unwrap();
            let map = guard.find_map(u32::from(map_id), instance_id).unwrap().map();
            let nearby = map.nearby_cell_guids_like_cpp(0.0, 0.0, 10.0);
            let adds: Vec<_> = nearby
                .grid
                .creatures
                .iter()
                .filter_map(|&g| map.get_typed_creature(g))
                .filter(|c| c.entry() == 99_901)
                .collect();
            assert_eq!(adds.len(), 2);
            for add in adds {
                assert_eq!(add.faction(), 14);
                assert_eq!(add.unit().attacking(), Some(victim_guid));
            }
        }

        // 2. One-shot kill on unengaged non-boss leaves registry empty and persists nothing.
        let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
        let trash_key = (map_id, instance_id, trash_guid);
        let s_trash = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[trash_key], &[], 0, false);
        assert_eq!(s_trash.died, 0);
        assert!(s_trash.maps_to_persist.is_empty());
        assert!(registry.lock().unwrap().is_empty());

        // 3. One-shot kill on unengaged boss engages-and-dies in one pass, persists once, and clears registry.
        let boss_key = (map_id, instance_id, loken_guid);
        let s_one_shot = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[boss_key], &[], 0, false);
        assert_eq!(s_one_shot.died, 1);
        assert_eq!(s_one_shot.maps_to_persist, vec![(map_id, instance_id)]);
        assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 1 << 3);
        assert!(registry.lock().unwrap().is_empty());

        // 4. Duplicate one-shot death on already-Done boss does not emit duplicate persistence.
        let s_again = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[boss_key], &[], 0, false);
        assert_eq!(s_again.died, 1);
        assert!(s_again.maps_to_persist.is_empty());
        assert!(registry.lock().unwrap().is_empty());

        instance_script_clear_like_cpp(map_id, instance_id);
    }
}
